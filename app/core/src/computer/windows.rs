//! Windows: the Start menu, the window in front, and the folders that Windows knows by name. The engine names the apps in
//! the same way, in `src/apps/windows.rs`.

use super::App;
use crate::folders::Usual;
use crate::hands::Folder;
use std::ffi::OsString;
use std::fs::DirEntry;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::MetadataExt;
use std::path::PathBuf;
use std::sync::OnceLock;
use windows::Win32::Foundation::{CloseHandle, HWND};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Storage::EnhancedStorage::{PKEY_AppUserModel_ID, PKEY_Link_TargetParsingPath};
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, FILE_ATTRIBUTE_RECALL_ON_OPEN,
    FILE_ATTRIBUTE_SYSTEM, FILE_FLAGS_AND_ATTRIBUTES, GetDriveTypeW, GetLogicalDrives,
};
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_AppsFolder, FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music,
    FOLDERID_Pictures, FOLDERID_Videos, IEnumShellItems, IShellItem, IShellItem2, KF_FLAG_DEFAULT,
    SHGetKnownFolderItem, SHGetKnownFolderPath, SIGDN_NORMALDISPLAY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EVENT_SYSTEM_FOREGROUND, FindWindowExW, GW_HWNDNEXT, GetClassNameW, GetForegroundWindow, GetMessageW, GetWindow,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, MSG, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS,
};
use windows::core::{HSTRING, Interface, PCWSTR, PWSTR, w};

/// As `GetDriveTypeW` calls a disk that is built in.
const FIXED: u32 = 3;

/// Everything in the Start menu that starts an app. It runs on a thread that nothing else uses.
pub fn apps() -> Vec<App> {
    // SAFETY: only this thread uses the shell objects, and they are gone before it lets go of the shell.
    unsafe {
        let begun = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let apps = in_the_menu().unwrap_or_default();
        if begun.is_ok() {
            CoUninitialize();
        }
        apps
    }
}

unsafe fn in_the_menu() -> windows::core::Result<Vec<App>> {
    let mut apps = Vec::new();
    unsafe {
        let menu: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
        let inside: IEnumShellItems = menu.BindToHandler(None, &BHID_EnumItems)?;
        loop {
            let mut next = [None];
            inside.Next(&mut next, None)?;
            let [Some(item)] = next else { return Ok(apps) };
            let about = item.cast::<IShellItem2>().ok();
            let say = |what| about.as_ref()?.GetString(what).ok().and_then(|text| taken(text));
            // Pages and scripts lie in the menu too. An app from the store has no program there.
            let program = match say(&PKEY_Link_TargetParsingPath) {
                Some(path) if !path.to_lowercase().ends_with(".exe") => continue,
                Some(path) => PathBuf::from(path).file_stem().map(|name| name.to_string_lossy().into_owned()),
                None => say(&PKEY_AppUserModel_ID),
            };
            let name = item.GetDisplayName(SIGDN_NORMALDISPLAY).ok().and_then(|name| taken(name));
            apps.extend(name.map(|name| App { name, program: program.unwrap_or_default() }));
        }
    }
}

/// A text that Windows gave away.
unsafe fn taken(text: PWSTR) -> Option<String> {
    let read = unsafe { text.to_string() }.ok();
    unsafe { CoTaskMemFree(Some(text.0.cast())) };
    read.filter(|text| !text.is_empty())
}

/// The programs whose windows can be seen, the one that was used last first.
pub fn open() -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    // SAFETY: Windows answers for a window that has gone in the meantime that there is none.
    let mut window = unsafe { GetForegroundWindow() };
    for _ in 0..MOST_WINDOWS {
        let is_shown = unsafe { IsWindowVisible(window).as_bool() && !is_hidden_by_windows(window) };
        if is_shown && let Some(name) = Front::name_of(window).filter(|name| !all.contains(name)) {
            all.push(name);
        }
        let Ok(next) = (unsafe { GetWindow(window, GW_HWNDNEXT) }) else { break };
        window = next;
    }
    all
}

/// As many as nobody has open.
const MOST_WINDOWS: usize = 2000;

pub struct Front;

impl Front {
    pub fn new() -> Front {
        Front
    }

    /// While the person types to the eye, the app behind it is still the one that they mean.
    pub fn name(&mut self) -> Option<String> {
        // SAFETY: Windows answers for a window that has gone in the meantime that there is none.
        let mut window = unsafe { GetForegroundWindow() };
        for _ in 0..MOST_WINDOWS {
            let is_shown = unsafe { IsWindowVisible(window).as_bool() && !IsIconic(window).as_bool() };
            if is_shown && !unsafe { is_ours(window) } && !unsafe { is_hidden_by_windows(window) } {
                break;
            }
            window = unsafe { GetWindow(window, GW_HWNDNEXT) }.ok()?;
        }
        Self::name_of(window)
    }

    /// The name of an app from the store, or else the file name of its program without its ending.
    fn name_of(window: HWND) -> Option<String> {
        // SAFETY: a window that has gone in the meantime has no process, and every pointer is to a buffer of that length.
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process_of(window)).ok()?;
            let mut id = [0u16; 512];
            let mut length = id.len() as u32;
            let from_store = GetApplicationUserModelId(process, &mut length, Some(PWSTR(id.as_mut_ptr()))).is_ok();
            let name = if from_store && length > 1 {
                Some(String::from_utf16_lossy(&id[..length as usize - 1]))
            } else {
                let mut path = vec![0u16; 32768];
                let mut length = path.len() as u32;
                let read =
                    QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut length);
                let path = read.ok().map(|()| PathBuf::from(OsString::from_wide(&path[..length as usize])));
                path.and_then(|path| Some(path.file_stem()?.to_string_lossy().to_lowercase()))
            };
            let _ = CloseHandle(process);
            name
        }
    }
}

/// The eye's own windows belong to this program.
unsafe fn is_ours(window: HWND) -> bool {
    let mut process = 0;
    unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
    process == std::process::id()
}

/// Apps from the store that rest, and windows on another desktop, count as visible although nobody can see them.
unsafe fn is_hidden_by_windows(window: HWND) -> bool {
    let mut cloaked = 0u32;
    let asked =
        unsafe { DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&raw mut cloaked).cast(), size_of::<u32>() as u32) };
    asked.is_ok() && cloaked != 0
}

/// Apps from the store lie in a frame that belongs to another program.
unsafe fn process_of(window: HWND) -> u32 {
    let mut class = [0u16; 64];
    let mut process = 0;
    unsafe {
        let length = GetClassNameW(window, &mut class) as usize;
        let is_frame = String::from_utf16_lossy(&class[..length]) == "ApplicationFrameWindow";
        let inside = is_frame
            .then(|| FindWindowExW(Some(window), None, w!("Windows.UI.Core.CoreWindow"), PCWSTR::null()).ok())
            .flatten();
        GetWindowThreadProcessId(inside.unwrap_or(window), Some(&mut process));
    }
    process
}

/// Tells whenever another app comes to the front. Its thread sleeps in between.
pub fn watch_front(changed: impl Fn() + Send + Sync + 'static) {
    static CHANGED: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
    unsafe extern "system" fn came(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
        if let Some(changed) = CHANGED.get() {
            changed();
        }
    }
    if CHANGED.set(Box::new(changed)).is_err() {
        return;
    }
    let watch = || {
        let how = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
        // SAFETY: Windows calls `came` on this thread while it waits for messages, which it does until the program ends.
        unsafe {
            let hook = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(came), 0, 0, how);
            let mut message = MSG::default();
            while !hook.is_invalid() && GetMessageW(&mut message, None, 0, 0).0 > 0 {}
        }
    };
    let _ = std::thread::Builder::new().name("eyeline front".into()).spawn(watch);
}

/// Wherever it has been moved to, also into OneDrive.
pub fn usual(which: Usual) -> Option<PathBuf> {
    let folder = match which {
        Usual::Home => return super::home(),
        Usual::Downloads => FOLDERID_Downloads,
        Usual::Desktop => FOLDERID_Desktop,
        Usual::Documents => FOLDERID_Documents,
        Usual::Pictures => FOLDERID_Pictures,
        Usual::Videos => FOLDERID_Videos,
        Usual::Music => FOLDERID_Music,
    };
    // SAFETY: the text belongs to us, and `taken` gives it back.
    unsafe { taken(SHGetKnownFolderPath(&folder, KF_FLAG_DEFAULT, None).ok()?) }.map(PathBuf::from)
}

/// The person's own folder, and every disk that is built in.
pub fn places() -> Vec<PathBuf> {
    let drives = unsafe { GetLogicalDrives() };
    let disks = (0..26u8).filter(|bit| drives >> bit & 1 == 1).map(|bit| format!(r"{}:\", char::from(b'A' + bit)));
    let disks = disks.filter(|disk| unsafe { GetDriveTypeW(&HSTRING::from(disk.as_str())) } == FIXED);
    super::home().into_iter().chain(disks.map(PathBuf::from)).collect()
}

fn has(entry: &DirEntry, any: FILE_FLAGS_AND_ATTRIBUTES) -> bool {
    entry.metadata().is_ok_and(|about| about.file_attributes() & any.0 != 0)
}

pub fn is_hidden(entry: &DirEntry) -> bool {
    has(entry, FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM)
}

/// What is in it is still on the internet, and would be fetched.
pub fn is_elsewhere(entry: &DirEntry) -> bool {
    has(entry, FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_RECALL_ON_OPEN | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS)
}

/// There is no list of all folders that can be asked for sure: people switch the one for the search off.
pub fn search(_: &[String]) -> Option<Vec<Folder>> {
    None
}

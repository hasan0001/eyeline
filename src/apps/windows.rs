//! The apps of a Windows computer: their windows, who is in front, how they come forward, and how they are started and
//! open documents.

use super::documents::{is_elsewhere, plain, quoted, runs};
use super::{App, Hit};
use crate::hub::lock;
use crate::quiet::Rect;
use crate::rank::{Rank, this_thread};
use std::collections::HashMap;
use std::ffi::{OsString, c_void};
use std::mem::size_of;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, mpsc};
use std::thread::sleep;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Dwm::{
    DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DWMWINDOWATTRIBUTE, DwmGetWindowAttribute,
};
use windows::Win32::Security::{
    GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TOKEN_MANDATORY_LABEL, TOKEN_QUERY,
    TokenIntegrityLevel,
};
use windows::Win32::Storage::EnhancedStorage::PKEY_Link_TargetParsingPath;
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::{
    CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance, CoIncrementMTAUsage,
    CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentProcess, GetCurrentThreadId, GetProcessId, OpenProcess, OpenProcessToken,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_MOVE, MOUSEEVENTF_VIRTUALDESK, MOUSEINPUT, SendInput,
};
use windows::Win32::UI::Shell::{
    ASSOCF_NONE, ASSOCSTR_EXECUTABLE, ApplicationActivationManager, AssocIsDangerous, AssocQueryStringW,
    BHID_EnumItems, FOLDERID_AppsFolder, IApplicationActivationManager, IEnumShellItems, IShellItem, IShellItem2,
    IShellItemArray, KF_FLAG_DEFAULT, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS,
    SHCreateItemFromParsingName, SHCreateShellItemArrayFromShellItem, SHELLEXECUTEINFOW, SHGetKnownFolderItem, SIGDN,
    SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING, ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, EnumWindows, FindWindowExW, GA_ROOT, GWL_EXSTYLE, GWL_STYLE, GetAncestor, GetClassNameW,
    GetCursorPos, GetForegroundWindow, GetSystemMetrics, GetWindowLongPtrW, GetWindowRect, GetWindowTextLengthW,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
    SM_YVIRTUALSCREEN, SW_RESTORE, SW_SHOWNOACTIVATE, SW_SHOWNORMAL, SetForegroundWindow, ShowWindowAsync,
    SwitchToThisWindow, WS_CAPTION, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP, WindowFromPoint,
};
use windows::core::{BOOL, HSTRING, Interface, PCWSTR, PWSTR, w};

pub use super::hands::{hands_off, presses, sending};

/// How long the shell may take to say what is installed or to start something.
const SHELL: Duration = Duration::from_secs(10);
/// How long what is installed is taken as known.
const FRESH: Duration = Duration::from_secs(30);
/// How long an app that was started may take until it is known by its window, before the caller waits on for it.
const SHOWS: Duration = Duration::from_secs(3);
/// How long a document may take until a window has it.
const OPENS: Duration = Duration::from_secs(6);
/// What lies behind and beside every window. They belong to the program that also shows folders.
const SHELL_WINDOWS: [&str; 4] = ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"];

/// A window as the owner sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    pub number: i64,
    pub pid: u32,
    pub frame: Rect,
    /// The desktop or the taskbar.
    pub is_shell: bool,
}

pub fn handle(number: i64) -> HWND {
    HWND(number as isize as *mut c_void)
}

fn number(window: HWND) -> i64 {
    window.0 as isize as i64
}

pub fn wide(text: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

/// Every window that can be seen or is minimised, front to back.
pub fn windows() -> Vec<Window> {
    every_window().into_iter().filter_map(seen).collect()
}

fn every_window() -> Vec<HWND> {
    unsafe extern "system" fn take(window: HWND, list: LPARAM) -> BOOL {
        // SAFETY: the list below, which outlives the call.
        unsafe { &mut *(list.0 as *mut Vec<HWND>) }.push(window);
        true.into()
    }
    let mut all: Vec<HWND> = Vec::new();
    let _ = unsafe { EnumWindows(Some(take), LPARAM(&raw mut all as isize)) };
    all
}

fn seen(window: HWND) -> Option<Window> {
    if !unsafe { IsWindowVisible(window) }.as_bool() || is_cloaked(window) {
        return None;
    }
    let class = class(window);
    let is_shell = SHELL_WINDOWS.contains(&class.as_str());
    let style = unsafe { GetWindowLongPtrW(window, GWL_EXSTYLE) } as u32;
    let untitled = unsafe { GetWindowTextLengthW(window) } == 0;
    // Clicks go through the first kind. The second are tips and shadows, except for open menus.
    let is_nothing = style & WS_EX_TRANSPARENT.0 != 0
        || style & WS_EX_TOOLWINDOW.0 != 0 && untitled && !is_shell && class != MENU
        || class.is_empty();
    let frame = frame(window).filter(|frame| !frame.is_empty())?;
    (!is_nothing).then(|| Window { number: number(window), pid: pid_of(window), frame, is_shell })
}

/// Every small window of a program that lies on top without a title, such as its open menus, front to back.
pub fn popups(pid: u32) -> Vec<HWND> {
    let is_popup = |window: &HWND| {
        let style = unsafe { GetWindowLongPtrW(*window, GWL_STYLE) } as u32;
        // The list of a box lies on top of everything, but is not marked as such.
        let is_marked = style & WS_POPUP.0 != 0 && style & WS_CAPTION.0 != WS_CAPTION.0;
        is_marked || class(*window).eq_ignore_ascii_case("ComboLBox")
    };
    let of_program = |window: &HWND| unsafe { IsWindowVisible(*window) }.as_bool() && pid_of(*window) == pid;
    let all = every_window().into_iter().filter(of_program).filter(is_popup);
    all.filter(|window| !is_cloaked(*window) && !SHELL_WINDOWS.contains(&class(*window).as_str())).collect()
}

/// The class of the window that a classic menu opens in.
const MENU: &str = "#32768";

pub fn class(window: HWND) -> String {
    let mut name = [0u16; 128];
    let length = unsafe { GetClassNameW(window, &mut name) };
    String::from_utf16_lossy(&name[..length.max(0) as usize])
}

fn attribute<T: Default>(window: HWND, which: DWMWINDOWATTRIBUTE) -> Option<T> {
    let mut value = T::default();
    unsafe { DwmGetWindowAttribute(window, which, (&raw mut value).cast(), size_of::<T>() as u32) }.ok()?;
    Some(value)
}

/// Windows keeps such windows for apps that sleep, and for other virtual desktops.
fn is_cloaked(window: HWND) -> bool {
    attribute::<u32>(window, DWMWA_CLOAKED).is_some_and(|why| why != 0)
}

/// Where a window is, without the edge around it that nobody sees.
pub fn frame(window: HWND) -> Option<Rect> {
    let outer = || {
        let mut outer = RECT::default();
        unsafe { GetWindowRect(window, &mut outer) }.ok().map(|()| outer)
    };
    attribute::<RECT>(window, DWMWA_EXTENDED_FRAME_BOUNDS).or_else(outer).map(rect)
}

pub fn rect(of: RECT) -> Rect {
    let (x, y) = (f64::from(of.left), f64::from(of.top));
    Rect { x, y, w: f64::from(of.right) - x, h: f64::from(of.bottom) - y }
}

/// The program that a window is of. Apps from the store lie in a frame that belongs to another program.
pub fn pid_of(window: HWND) -> u32 {
    let of = |window| {
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
        pid
    };
    if class(window) == "ApplicationFrameWindow"
        && let Ok(inside) =
            unsafe { FindWindowExW(Some(window), None, w!("Windows.UI.Core.CoreWindow"), PCWSTR::null()) }
    {
        return of(inside);
    }
    of(window)
}

/// A process that is asked something, let go at the end.
struct Process(HANDLE);

impl Process {
    fn open(pid: u32) -> Option<Process> {
        unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok().map(Process)
    }

    fn program(&self) -> Option<PathBuf> {
        let mut path = vec![0u16; 32768];
        let mut length = path.len() as u32;
        let into = PWSTR(path.as_mut_ptr());
        unsafe { QueryFullProcessImageNameW(self.0, PROCESS_NAME_WIN32, into, &mut length) }.ok()?;
        Some(OsString::from_wide(&path[..length as usize]).into())
    }

    /// The name that Windows knows an app from the store by.
    fn package(&self) -> Option<String> {
        let mut id = [0u16; 512];
        let mut length = id.len() as u32;
        let known = unsafe { GetApplicationUserModelId(self.0, &mut length, Some(PWSTR(id.as_mut_ptr()))) };
        (known.is_ok() && length > 1).then(|| String::from_utf16_lossy(&id[..length as usize - 1]))
    }

    /// How much Windows trusts it. A program reaches no window of one that is trusted more.
    fn trust(&self) -> Option<u32> {
        let mut token = HANDLE::default();
        unsafe { OpenProcessToken(self.0, TOKEN_QUERY, &mut token) }.ok()?;
        let token = Process(token);
        // Room for the label and its identifier, in the size that keeps the pointer in it aligned.
        let mut label = [0u64; 16];
        let (into, mut length) = (label.as_mut_ptr().cast(), 0);
        let size = size_of_val(&label) as u32;
        unsafe { GetTokenInformation(token.0, TokenIntegrityLevel, Some(into), size, &mut length) }.ok()?;
        // SAFETY: Windows wrote a label, whose identifier lies behind it.
        unsafe {
            let id = (*label.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
            let last = u32::from(*GetSidSubAuthorityCount(id)).checked_sub(1)?;
            Some(*GetSidSubAuthority(id, last))
        }
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

pub fn executable(pid: u32) -> Option<PathBuf> {
    Process::open(pid)?.program()
}

/// Whether Windows keeps this program out of our reach, as it does with one that runs as administrator. What is sent to
/// it gets lost, and nobody says so.
pub fn is_out_of_reach(pid: u32) -> bool {
    static OURS: LazyLock<Option<u32>> = LazyLock::new(|| {
        let ours = std::mem::ManuallyDrop::new(Process(unsafe { GetCurrentProcess() }));
        ours.trust()
    });
    let Some(ours) = *OURS else { return false };
    // One that may not even be asked is trusted more.
    Process::open(pid).is_some_and(|process| process.trust().is_none_or(|trust| trust > ours))
}

/// What the person hears of it.
pub fn out_of_reach(app: &App) -> String {
    format!("{} runs as administrator, so Eyeline can see it but cannot click or type in it", app.name)
}

/// Whether a program belongs to Eyeline. No AI may use its windows, so in doubt it does.
fn is_ours(program: &Path) -> bool {
    static HERE: LazyLock<Option<PathBuf>> =
        LazyLock::new(|| Some(std::env::current_exe().ok()?.canonicalize().ok()?.parent()?.to_path_buf()));
    let named = program.file_name().is_some_and(|name| name.to_string_lossy().to_lowercase().starts_with("eyeline"));
    let beside = || program.canonicalize().ok().is_some_and(|program| program.parent() == HERE.as_deref());
    named || HERE.is_some() && beside()
}

/// What is known of a program does not change while it is there.
static NAMES: LazyLock<Mutex<HashMap<Program, App>>> = LazyLock::new(Mutex::default);

/// A file, and the packaged app that it runs as, if it is one.
type Program = (PathBuf, Option<String>);

pub fn app_of(pid: u32) -> Result<App, String> {
    let unknown = || format!("Windows does not say which program has the process id {pid}");
    let process = Process::open(pid).ok_or_else(unknown)?;
    let key = (process.program().ok_or_else(unknown)?, process.package());
    if let Some(app) = lock(&NAMES).get(&key) {
        return Ok(App { pid, ..app.clone() });
    }
    let (program, package) = &key;
    let file = program.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let stem = program.file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
    let name = package.as_deref().and_then(packaged_name).or_else(|| described(program)).unwrap_or(file);
    let id = if is_ours(program) { crate::bar::BUNDLE_ID.into() } else { package.clone().unwrap_or(stem) };
    let app = App { name, bundle_id: Some(id), pid };
    lock(&NAMES).insert(key, app.clone());
    Ok(app)
}

/// The name that the maker of a program gave it.
fn described(program: &Path) -> Option<String> {
    let path = wide(program);
    let path = PCWSTR(path.as_ptr());
    let size = unsafe { GetFileVersionInfoSizeW(path, None) };
    if size == 0 {
        return None;
    }
    let mut about = vec![0u32; size.div_ceil(4) as usize];
    unsafe { GetFileVersionInfoW(path, None, size, about.as_mut_ptr().cast()) }.ok()?;
    let read = |what: &str| {
        let (mut at, mut length) = (std::ptr::null_mut::<c_void>(), 0u32);
        let found = unsafe { VerQueryValueW(about.as_ptr().cast(), &HSTRING::from(what), &mut at, &mut length) };
        // SAFETY: Windows points into `about`, at this many units of two bytes, or of one for the languages.
        (found.as_bool() && !at.is_null() && length > 0).then_some((at.cast::<u16>().cast_const(), length as usize))
    };
    let (languages, bytes) = read(r"\VarFileInfo\Translation")?;
    let languages = unsafe { std::slice::from_raw_parts(languages, bytes / 2) };
    ["FileDescription", "ProductName", "InternalName"].iter().find_map(|what| {
        languages.as_chunks::<2>().0.iter().find_map(|language| {
            let (text, length) = read(&format!(r"\StringFileInfo\{:04x}{:04x}\{what}", language[0], language[1]))?;
            let text = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(text, length) });
            let text = text.split('\0').next()?.trim().to_string();
            (!text.is_empty()).then_some(text)
        })
    })
}

/// The name that the Start menu has for an app from the store.
fn packaged_name(id: &str) -> Option<String> {
    let place = wide(format!(r"shell:AppsFolder\{id}"));
    let name = in_shell(move || {
        let item: IShellItem = unsafe { SHCreateItemFromParsingName(PCWSTR(place.as_ptr()), None) }.ok()?;
        display_name(&item, SIGDN_NORMALDISPLAY)
    });
    name.ok()?
}

/// Applications with a window, front to back, each once.
fn open_apps() -> Vec<App> {
    let mut apps: Vec<App> = Vec::new();
    for window in windows() {
        if !apps.iter().any(|known| known.pid == window.pid)
            && let Ok(app) = app_of(window.pid)
        {
            apps.push(app);
        }
    }
    apps
}

/// The app with this name, which may be the one that its program has or the one in the Start menu.
pub fn running(name: &str) -> Result<Option<App>, String> {
    let open = open_apps();
    if let Some(app) = open.iter().find(|app| app.is(name)) {
        return Ok(Some(app.clone()));
    }
    let Some(known) = installed(name).ok().flatten() else { return Ok(None) };
    Ok(open.into_iter().find(|app| known.is(app)))
}

pub fn has_window(app: &App) -> bool {
    windows().iter().any(|window| window.pid == app.pid && !window.is_shell)
}

/// The application that receives typed keys right now.
pub fn keyboard_target() -> Result<App, String> {
    let front = unsafe { GetForegroundWindow() };
    if front.is_invalid() { Err("Windows names no active window".into()) } else { app_of(pid_of(front)) }
}

/// The uppermost window at a place, as a press of the mouse finds it.
pub fn window_at(x: f64, y: f64) -> Option<HWND> {
    let there = unsafe { WindowFromPoint(POINT { x: x.round() as i32, y: y.round() as i32 }) };
    let top = unsafe { GetAncestor(there, GA_ROOT) };
    (!top.is_invalid()).then_some(top)
}

/// What a mouse press at a point would land on. Windows brings that window forward with the press.
pub fn at(x: f64, y: f64) -> Result<Hit, String> {
    let app = app_of(pid_of(window_at(x, y).ok_or("Windows names no window there")?))?;
    if is_out_of_reach(app.pid) { Err(out_of_reach(&app)) } else { Ok(Hit { app, needs_front: false }) }
}

/// The window of an app that is meant when it is to come forward.
fn front_window(app: &App, point: Option<(f64, f64)>) -> Option<HWND> {
    let all = windows();
    let mut of_app = all.iter().filter(|window| window.pid == app.pid && !window.is_shell);
    let there = point.and_then(|at| of_app.clone().find(|window| window.frame.has(at)));
    there.or_else(|| of_app.next()).map(|window| handle(window.number))
}

pub fn bring_forward(app: &App, point: Option<(f64, f64)>) -> Result<(), String> {
    if is_out_of_reach(app.pid) {
        return Err(out_of_reach(app));
    }
    let window = front_window(app, point).ok_or(format!("{} has no window to bring forward", app.name))?;
    unsafe {
        if IsIconic(window).as_bool() {
            let _ = ShowWindowAsync(window, SW_RESTORE);
        }
        // Only the program that had the last input may bring a window forward. A move of the mouse by nothing is one.
        send_mouse(MOUSEINPUT::default());
        let _ = SetForegroundWindow(window);
    }
    Ok(())
}

fn send_mouse(what: MOUSEINPUT) {
    sending();
    let what = MOUSEINPUT { dwExtraInfo: super::hands::OURS, ..what };
    let event = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: what } };
    unsafe { SendInput(&[event], size_of::<INPUT>() as i32) };
}

pub fn pointer() -> Option<(i32, i32)> {
    let mut at = POINT::default();
    unsafe { GetCursorPos(&mut at) }.ok().map(|()| (at.x, at.y))
}

/// Move the pointer, on whichever display. An error means that it is not there, so that nothing is clicked elsewhere.
pub fn move_pointer(x: i32, y: i32) -> Result<(), String> {
    let of = |which| unsafe { GetSystemMetrics(which) };
    let (left, top) = (of(SM_XVIRTUALSCREEN), of(SM_YVIRTUALSCREEN));
    // Windows counts 65536 steps over all displays together, and rounds down.
    let steps = |at: i32, size: i32| ((f64::from(at) + 0.5) * 65536.0 / f64::from(size.max(1))) as i32;
    send_mouse(MOUSEINPUT {
        dx: steps(x - left, of(SM_CXVIRTUALSCREEN)),
        dy: steps(y - top, of(SM_CYVIRTUALSCREEN)),
        dwFlags: MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
        ..MOUSEINPUT::default()
    });
    for _ in 0..10 {
        if pointer().is_some_and(|(now_x, now_y)| (now_x - x).abs() <= 2 && (now_y - y).abs() <= 2) {
            return Ok(());
        }
        sleep(Duration::from_millis(5));
    }
    Err("Windows did not move the pointer, so nothing was clicked".into())
}

pub type Way = (&'static str, fn(&App));
pub const WAYS_FORWARD: [Way; 2] = [("the thread in front", with_the_front), ("the switcher", with_the_switcher)];

/// As a part of the program that is in front, which may do it.
fn with_the_front(app: &App) {
    let Some(window) = front_window(app, None) else { return };
    unsafe {
        let ours = GetCurrentThreadId();
        let front = GetWindowThreadProcessId(GetForegroundWindow(), None);
        let joined = front != 0 && front != ours && AttachThreadInput(ours, front, true).as_bool();
        let _ = BringWindowToTop(window);
        let _ = SetForegroundWindow(window);
        if joined {
            let _ = AttachThreadInput(ours, front, false);
        }
    }
}

/// As Alt and Tab do it.
fn with_the_switcher(app: &App) {
    if let Some(window) = front_window(app, None) {
        unsafe { SwitchToThisWindow(window, true) };
    }
}

pub fn says_front(_app: &App) -> Option<bool> {
    None
}

pub fn says_it_is_front() -> Option<App> {
    None
}

/// Whether no window of another app lies above those of this one.
pub fn is_uppermost(app: &App) -> bool {
    windows().iter().find(|window| !window.is_shell).is_some_and(|window| window.pid == app.pid)
}

/// Before real keys: whether they could reach a password field.
pub fn may_be_secret() -> bool {
    secure_input()
}

/// Whether a password field has the keyboard, or nobody can tell.
pub fn secure_input() -> bool {
    crate::quiet::windows::is_secret_focused()
}

/// An app in the Start menu.
#[derive(Clone, Debug)]
pub struct Installed {
    pub name: String,
    id: String,
    /// The program, unless it is an app from the store.
    program: Option<PathBuf>,
}

impl Installed {
    fn is(&self, app: &App) -> bool {
        let same = |id: &str| id.eq_ignore_ascii_case(&self.id);
        let program = || Some(executable(app.pid)?.as_os_str().eq_ignore_ascii_case(self.program.as_ref()?));
        app.bundle_id.as_deref().is_some_and(same) || program() == Some(true)
    }

    /// Whether it starts an app, and not a page or a script that lies in the Start menu too.
    fn is_app(&self) -> bool {
        self.program.as_ref().is_none_or(|p| p.extension().is_some_and(|end| end.eq_ignore_ascii_case("exe")))
    }
}

/// Run something in the shell, which wants a thread of its own kind and may never answer.
fn in_shell<T: Send + 'static>(what: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    let (tell, told) = mpsc::channel();
    let run = move || {
        this_thread(Rank::Answers);
        let begun = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
        let _ = tell.send(what());
        if begun.is_ok() {
            unsafe { CoUninitialize() };
        }
    };
    std::thread::Builder::new().name("shell".into()).spawn(run).map_err(|e| e.to_string())?;
    told.recv_timeout(SHELL).map_err(|_| "Windows did not answer in time".into())
}

/// Whoever uses an object of Windows calls this first, on whatever thread. From then on every thread that has said
/// nothing else may use them, until the program ends.
pub fn use_objects() {
    static BEGUN: LazyLock<bool> = LazyLock::new(|| unsafe { CoIncrementMTAUsage() }.is_ok());
    if !*BEGUN {
        crate::trace(|| "Windows does not let this program use its objects".into());
    }
}

/// A text that the shell gave away.
fn taken(text: PWSTR) -> Option<String> {
    let read = unsafe { text.to_string() }.ok();
    unsafe { CoTaskMemFree(Some(text.0.cast())) };
    read.filter(|text| !text.is_empty())
}

fn display_name(item: &IShellItem, which: SIGDN) -> Option<String> {
    taken(unsafe { item.GetDisplayName(which) }.ok()?)
}

/// Everything in the Start menu that starts an app.
fn all_installed() -> Result<Arc<Vec<Installed>>, String> {
    static KNOWN: Mutex<Option<(Instant, Arc<Vec<Installed>>)>> = Mutex::new(None);
    if let Some((read, known)) = &*lock(&KNOWN)
        && read.elapsed() < FRESH
    {
        return Ok(known.clone());
    }
    let read = || -> windows::core::Result<Vec<Installed>> {
        let folder: IShellItem = unsafe { SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None) }?;
        let inside: IEnumShellItems = unsafe { folder.BindToHandler(None, &BHID_EnumItems) }?;
        let mut found = Vec::new();
        loop {
            let mut next = [None];
            unsafe { inside.Next(&mut next, None) }?;
            let [Some(item)] = next else { return Ok(found) };
            let program =
                || taken(unsafe { item.cast::<IShellItem2>().ok()?.GetString(&PKEY_Link_TargetParsingPath) }.ok()?);
            if let (Some(name), Some(id)) =
                (display_name(&item, SIGDN_NORMALDISPLAY), display_name(&item, SIGDN_PARENTRELATIVEPARSING))
            {
                found.push(Installed { name, id, program: program().map(PathBuf::from) });
            }
        }
    };
    // The error belongs to the thread that got it, so it is put into words there.
    let read = move || read().map_err(|e| format!("Windows does not say what is installed ({})", e.message()));
    let mut found = in_shell(read)??;
    found.retain(Installed::is_app);
    let found = Arc::new(found);
    *lock(&KNOWN) = Some((Instant::now(), found.clone()));
    Ok(found)
}

fn installed(name: &str) -> Result<Option<Installed>, String> {
    let wanted = name.trim().to_lowercase();
    let all = all_installed()?;
    let stem = |app: &Installed| Some(app.program.as_ref()?.file_stem()?.to_string_lossy().to_lowercase());
    let by_name = all.iter().find(|app| app.name.trim().to_lowercase() == wanted);
    let by_id = || all.iter().find(|app| app.id.to_lowercase() == wanted || stem(app).as_ref() == Some(&wanted));
    Ok(by_name.or_else(by_id).cloned())
}

pub fn is_installed(name: &str) -> bool {
    matches!(installed(name), Ok(Some(_)))
}

/// An installed app that an AI may use.
fn place_of(name: &str) -> Result<Installed, String> {
    let found = installed(name)?.ok_or_else(|| format!("no app called {name:?} is in the Start menu"))?;
    let ours = found.program.as_deref().is_some_and(is_ours) || found.name.to_lowercase().starts_with("eyeline");
    if ours { Err(crate::input::BAR.into()) } else { Ok(found) }
}

/// What the shell is asked to open, and with what. Tells the process that it began, if it says.
fn execute(file: &str, arguments: Option<String>, front: bool) -> Result<Option<u32>, String> {
    let (file, arguments) = (wide(file), arguments.map(wide));
    // An app shows the folder that it begins in, or saves there, and that is not ours.
    let home = std::env::home_dir().map(wide);
    let mut about = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_FLAG_NO_UI | SEE_MASK_NOASYNC,
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: arguments.as_ref().map_or(PCWSTR::null(), |text| PCWSTR(text.as_ptr())),
        lpDirectory: home.as_ref().map_or(PCWSTR::null(), |dir| PCWSTR(dir.as_ptr())),
        nShow: if front { SW_SHOWNORMAL.0 } else { SW_SHOWNOACTIVATE.0 },
        ..SHELLEXECUTEINFOW::default()
    };
    unsafe { ShellExecuteExW(&mut about) }.map_err(|e| format!("Windows refused ({})", e.message()))?;
    if about.hProcess.is_invalid() {
        return Ok(None);
    }
    let begun = Process(about.hProcess);
    Ok(Some(unsafe { GetProcessId(begun.0) }).filter(|pid| *pid != 0))
}

/// Open a page in the default browser.
pub fn open_page(url: &str) -> bool {
    let url = url.to_string();
    in_shell(move || execute(&url, None, true)).is_ok_and(|opened| opened.is_ok())
}

/// Start an app by its name in the Start menu. Tells which one it is if it is to stay behind the others.
pub fn launch(name: &str, front: bool) -> Result<Option<App>, String> {
    let app = place_of(name)?;
    let place = format!(r"shell:AppsFolder\{}", app.id);
    let pid =
        in_shell(move || execute(&place, None, front))?.map_err(|e| format!("{name} could not be started: {e}"))?;
    if front {
        return Ok(None);
    }
    let began = Instant::now();
    while began.elapsed() < SHOWS {
        if let Some(app) = running(name)? {
            return Ok(Some(app));
        }
        sleep(Duration::from_millis(50));
    }
    let begun = pid.and_then(|pid| app_of(pid).ok());
    begun.map(Some).ok_or_else(|| format!("{name} was started, but shows no window yet; look at a new frame"))
}

/// The folder or document at an absolute path. Programs and scripts are refused, because opening one runs it.
pub fn openable(path: &Path) -> Result<PathBuf, String> {
    let shown = path.display();
    if let Some(why) = is_elsewhere(&path.to_string_lossy()) {
        return Err(format!("{shown} {why}"));
    }
    let real = path.canonicalize().map_err(|e| format!("{shown} cannot be opened ({e})"))?;
    let more = std::env::var("PATHEXT").unwrap_or_default();
    let is_program = |path: &Path| {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let end = path.extension().map(|end| wide(format!(".{}", end.to_string_lossy())));
        // Windows has a list of its own of what it warns about.
        let is_known = end.is_some_and(|end| unsafe { AssocIsDangerous(PCWSTR(end.as_ptr())) }.as_bool());
        runs(&name, &more) || is_known
    };
    // A folder can have the name of a web page, but one with a number in braces shows something else than files.
    let refused =
        if real.is_dir() { real.to_string_lossy().contains(".{") } else { is_program(path) || is_program(&real) };
    if refused {
        return Err(format!(
            "{shown} is a program or a script, and only folders and documents are opened; open_app starts an app"
        ));
    }
    Ok(plain(&real.to_string_lossy()).into())
}

/// The program that opens files like this one.
fn opener(path: &Path) -> Option<PathBuf> {
    if path.is_dir() {
        return Some(PathBuf::from(std::env::var_os("SystemRoot")?).join("explorer.exe"));
    }
    program_for(&format!(".{}", path.extension()?.to_string_lossy()))
}

/// The program that opens an ending, or a kind of address such as "https".
fn program_for(what: &str) -> Option<PathBuf> {
    let end = wide(what);
    let mut program = vec![0u16; 1024];
    let mut length = program.len() as u32;
    let into = Some(PWSTR(program.as_mut_ptr()));
    let (end, open) = (PCWSTR(end.as_ptr()), w!("open"));
    unsafe { AssocQueryStringW(ASSOCF_NONE, ASSOCSTR_EXECUTABLE, end, open, into, &mut length) }.ok().ok()?;
    Some(OsString::from_wide(program.split(|unit| *unit == 0).next()?).into())
}

/// Open what `openable` gave, with the app of this name or the one that always opens such files. Tells who has it.
pub fn open(path: &Path, with: Option<&str>, front: bool) -> Result<App, String> {
    hand_on(&path.to_string_lossy(), || opener(path), with, front)
}

/// Show a page of the web, in this app or the default browser.
pub fn open_url(url: &str, with: Option<&str>, front: bool) -> Result<App, String> {
    hand_on(url, || program_for("https"), with, front)
}

/// Have the shell open something, with the app of this name or the program that always does so.
fn hand_on(
    what: &str,
    opener: impl FnOnce() -> Option<PathBuf>,
    with: Option<&str>,
    front: bool,
) -> Result<App, String> {
    let before: Vec<i64> = windows().iter().map(|window| window.number).collect();
    let with = with.map(place_of).transpose()?;
    let by = with.as_ref().map_or_else(opener, |app| app.program.clone());
    if by.as_deref().is_some_and(is_ours) {
        return Err(crate::input::BAR.into());
    }
    let file = what.to_string();
    let app = with.clone();
    let begun = in_shell(move || match app {
        None => execute(&file, None, front),
        Some(Installed { program: Some(program), .. }) => {
            execute(&program.to_string_lossy(), Some(quoted(&file)), front)
        }
        Some(Installed { id, .. }) => {
            activate(&id, &file).map(Some).map_err(|e| format!("Windows refused ({})", e.message()))
        }
    })?;
    let pid = begun.map_err(|e| format!("{what} was not opened: {e}"))?;
    let began = Instant::now();
    let is_it = |app: &App| {
        Some(app.pid) == pid
            || with.as_ref().is_some_and(|known| known.is(app))
            || by.as_ref().is_some_and(|by| {
                executable(app.pid).is_some_and(|program| program.as_os_str().eq_ignore_ascii_case(by))
            })
    };
    while began.elapsed() < OPENS {
        let new = windows().into_iter().filter(|window| !window.is_shell && !before.contains(&window.number));
        let new: Vec<App> = new.filter_map(|window| app_of(window.pid).ok()).collect();
        if let Some(app) = new.iter().find(|app| is_it(app)) {
            return Ok(app.clone());
        }
        // An app that is open already may show the document in a window that was there, and Windows does not always know
        // who opens it.
        if began.elapsed() >= SHOWS
            && let Some(app) = open_apps().into_iter().find(is_it).or(new.into_iter().next())
        {
            return Ok(app);
        }
        sleep(Duration::from_millis(50));
    }
    Err(format!("{what} was handed on, but no app shows it yet; look at a new frame"))
}

fn activate(id: &str, file: &str) -> windows::core::Result<u32> {
    let (id, file) = (wide(id), wide(file));
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(file.as_ptr()), None)?;
        let items: IShellItemArray = SHCreateShellItemArrayFromShellItem(&item)?;
        let apps: IApplicationActivationManager =
            CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_LOCAL_SERVER)?;
        apps.ActivateForFile(PCWSTR(id.as_ptr()), &items, w!("open"))
    }
}

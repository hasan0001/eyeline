//! Windows. A layered window keeps its picture in the window manager, which mixes it with what is behind it. Nothing has to
//! be painted again when another window has been over it, and there are no soft edges on a black box.
//!
//! winit makes these windows, and from then on their style, place, size and picture are set here only: winit would set the
//! style back to one of its own with each of its calls for them.

use super::{attributes, blue_first, is_page, theme};
use crate::look::Taste;
use crate::panel::{Piece, Shown};
use crate::place::{Rect, Screen};
use parts::Tell;
use std::ffi::c_void;
use std::io::Error;
use std::ptr::{null, null_mut};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Duration;
use tiny_skia::Pixmap;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, CreateCompatibleDC,
    CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDeviceCaps, GetMonitorInfoW, HBITMAP, HDC,
    HGDIOBJ, HMONITOR, MONITORINFO, ReleaseDC, SelectObject, SetDIBitsToDevice, VERTSIZE,
};
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetDoubleClickTime, GetKeyState, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey, VK_ESCAPE, VK_LBUTTON, VK_RBUTTON,
};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass, ShellExecuteW};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    ASFW_ANY, AllowSetForegroundWindow, GWL_EXSTYLE, GWL_STYLE, GetCursorPos, GetForegroundWindow, GetMessageExtraInfo,
    HWND_TOPMOST, IsWindow, MA_NOACTIVATE, SPI_GETCLIENTAREAANIMATION, SPI_GETHIGHCONTRAST, SW_HIDE, SW_SHOWNOACTIVATE,
    SW_SHOWNORMAL, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetForegroundWindow,
    SetWindowDisplayAffinity, SetWindowLongPtrW, SetWindowPos, ShowWindow, SystemParametersInfoW, ULW_ALPHA,
    UpdateLayeredWindow, WDA_EXCLUDEFROMCAPTURE, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_HOTKEY, WM_MOUSEACTIVATE,
    WM_SETTINGCHANGE, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event_loop::{ActiveEventLoop, EventLoopBuilder};
use winit::platform::windows::{MonitorHandleExtWindows, WindowAttributesExtWindows};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

/// How the engine marks the clicks that it makes for the AI: `EVENT_MARKER` of enigo.
const ENGINE: isize = 100;

/// Tells when a screen has come, gone or changed, or the system looks different.
static CHANGED: OnceLock<Tell<()>> = OnceLock::new();

/// Hears of Esc while the screen is dark.
static ESCAPES: Mutex<Option<Tell<()>>> = Mutex::new(None);
/// The number of that key, among those that a window can ask for.
const ESCAPE: i32 = 1;

/// The menu lies above all the others.
pub const MENU_IS_BELOW: bool = false;

pub fn prepare<T>(_: &mut EventLoopBuilder<T>) {}

pub struct Pane {
    window: Window,
    handle: HWND,
    piece: Piece,
    picture: Option<Sheet>,
    is_there: bool,
    /// The window that had the keyboard before this one.
    before: HWND,
}

impl Pane {
    pub fn new(events: &ActiveEventLoop, piece: Piece, taste: Taste) -> Result<Pane, String> {
        let is_plain = piece.is_plain();
        let mut attributes = attributes(piece, taste).with_drag_and_drop(false);
        if !is_plain {
            // winit's own way to be transparent is another one.
            attributes = attributes.with_transparent(false).with_skip_taskbar(true);
        }
        let window = events.create_window(attributes).map_err(|error| error.to_string())?;
        let handle = window.window_handle().map_err(|error| error.to_string())?.as_raw();
        let RawWindowHandle::Win32(handle) = handle else { return Err("not a window of Windows".into()) };
        let handle = handle.hwnd.get() as HWND;
        if !is_plain {
            let mut style = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
            if !takes_keys(piece) {
                style |= WS_EX_NOACTIVATE;
            }
            if piece.is_only_seen() {
                style |= WS_EX_TRANSPARENT;
            }
            // SAFETY: the window is ours and lives. The procedure below needs nothing but its number.
            unsafe {
                SetWindowLongPtrW(handle, GWL_STYLE, WS_POPUP as isize);
                SetWindowLongPtrW(handle, GWL_EXSTYLE, style as isize);
                let same = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED;
                SetWindowPos(handle, HWND_TOPMOST, 0, 0, 0, 0, same);
            }
        }
        // SAFETY: as above.
        unsafe { SetWindowSubclass(handle, Some(listen), 1, piece as usize) };
        // The AI sees the screen without the eye. Nobody can leave out a window from outside here, so it does so itself, and
        // is then missing in all other pictures of the screen too. Windows knows this since version 2004 of Windows 10.
        // SAFETY: a plain setting of our own window.
        if unsafe { SetWindowDisplayAffinity(handle, WDA_EXCLUDEFROMCAPTURE) } == 0 {
            eprintln!("The AI sees the eye in its pictures: {}", Error::last_os_error());
        }
        Ok(Pane { window, handle, piece, picture: None, is_there: false, before: null_mut() })
    }

    pub fn window(&self) -> &Window {
        &self.window
    }

    /// The pixels of a point there. The window of the first start can be moved to another screen by its title.
    pub fn dots(&self, screen: &Screen) -> f64 {
        if self.piece.is_plain() && self.is_there { self.window.scale_factor() } else { screen.dots }
    }

    /// It has to be drawn again although it has not changed.
    pub fn is_stale(&self) -> bool {
        false
    }

    pub fn show(&mut self, picture: Option<Pixmap>, shown: &Shown) {
        if let Some(sheet) = picture.as_ref().and_then(Sheet::new) {
            self.picture = Some(sheet);
        }
        let Some(sheet) = &self.picture else { return };
        let (x, y) = shown.screen.far((shown.rect.x, shown.rect.y));
        let (x, y) = (x.round() as i32, y.round() as i32);
        if self.piece.is_plain() {
            let size = PhysicalSize::new(sheet.size.cx as u32, sheet.size.cy as u32);
            if self.window.inner_size() != size {
                let _ = self.window.request_inner_size(size);
            }
            if !self.is_there {
                self.is_there = true;
                self.window.set_outer_position(PhysicalPosition::new(x, y));
                self.window.set_visible(true);
            }
            return self.window.request_redraw();
        }
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: (shown.opacity * 255.0).round() as u8,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        // SAFETY: window and picture are ours and live, and the call only reads what the pointers lead to.
        unsafe {
            let (place, from) = (POINT { x, y }, POINT { x: 0, y: 0 });
            UpdateLayeredWindow(self.handle, null_mut(), &place, &sheet.size, sheet.dc, &from, 0, &blend, ULW_ALPHA);
            if !self.is_there {
                self.is_there = true;
                ShowWindow(self.handle, SW_SHOWNOACTIVATE);
                SetWindowPos(self.handle, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                // Esc comes to this window while it is there, whoever has the keyboard.
                if self.piece == Piece::Lesson
                    && RegisterHotKey(self.handle, ESCAPE, MOD_NOREPEAT, VK_ESCAPE.into()) == 0
                {
                    eprintln!("Esc only works while the dark screen has the keyboard: {}", Error::last_os_error());
                }
            }
        }
    }

    /// Above all others again.
    pub fn forward(&mut self) {
        if self.piece.is_plain() {
            return self.window.set_minimized(false);
        }
        // SAFETY: a plain call for our own window.
        unsafe { SetWindowPos(self.handle, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
    }

    pub fn hide(&mut self) {
        self.is_there = false;
        if self.piece.is_plain() {
            return self.window.set_visible(false);
        }
        let before = std::mem::replace(&mut self.before, null_mut());
        // SAFETY: plain calls for our own window. The other one may be gone, which is asked before.
        unsafe {
            // The person goes on where they were, and not in whatever window lies next.
            if GetForegroundWindow() == self.handle && !before.is_null() && IsWindow(before) != 0 {
                SetForegroundWindow(before);
            }
            if self.piece == Piece::Lesson {
                UnregisterHotKey(self.handle, ESCAPE);
            }
            ShowWindow(self.handle, SW_HIDE);
        }
        self.picture = None;
    }

    /// False when it has to be tried again.
    pub fn take_keys(&mut self) -> bool {
        self.window.set_ime_allowed(self.piece.takes_keys());
        // SAFETY: plain calls for our own window.
        unsafe {
            let front = GetForegroundWindow();
            if front != self.handle {
                // From the menu to the field: the person was in neither of them before.
                self.before =
                    if BEFORE.with(|ours| ours.get().1 == front) { BEFORE.with(|ours| ours.get().0) } else { front };
                BEFORE.with(|ours| ours.set((self.before, self.handle)));
            }
            // Windows allows it only right after a click or a key of the person in one of our windows, which is so here. When
            // it does not, trying again would not help.
            SetForegroundWindow(self.handle);
        }
        true
    }

    /// Windows asks for the picture of an ordinary window again and again.
    pub fn paint(&mut self) {
        let Some(sheet) = self.picture.as_ref().filter(|_| self.piece.is_plain()) else { return };
        // SAFETY: the picture is as large as it says, and the device goes back at once.
        unsafe {
            let (dc, info) = (GetDC(self.handle), header(sheet.size));
            let (width, height) = (sheet.size.cx as u32, sheet.size.cy as u32);
            SetDIBitsToDevice(dc, 0, 0, width, height, 0, 0, 0, height, sheet.bits, &info, DIB_RGB_COLORS);
            ReleaseDC(self.handle, dc);
        }
    }

    pub fn suit(&mut self, taste: Taste) {
        if self.piece.is_plain() {
            self.window.set_theme(Some(theme(taste)));
        }
    }
}

thread_local! {
    /// Who had the keyboard before one of our windows took it, and which one that was.
    static BEFORE: std::cell::Cell<(HWND, HWND)> = const { std::cell::Cell::new((null_mut(), null_mut())) };
}

/// The menu has the keyboard while it is open, as the menus of Windows: a click elsewhere takes it away, and so closes it.
fn takes_keys(piece: Piece) -> bool {
    piece.takes_keys() || piece == Piece::Menu
}

/// A picture as Windows wants it.
struct Sheet {
    dc: HDC,
    bitmap: HBITMAP,
    last: HGDIOBJ,
    bits: *mut c_void,
    size: SIZE,
}

impl Sheet {
    fn new(picture: &Pixmap) -> Option<Sheet> {
        let size = SIZE { cx: picture.width() as i32, cy: picture.height() as i32 };
        let info = header(size);
        // SAFETY: Windows makes the room for the bits, of just this size, and we fill it.
        unsafe {
            let mut bits: *mut c_void = null_mut();
            let bitmap = CreateDIBSection(null_mut(), &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bitmap.is_null() || bits.is_null() {
                return None;
            }
            let from = blue_first(picture);
            std::ptr::copy_nonoverlapping(from.as_ptr(), bits.cast::<u8>(), from.len());
            let dc = CreateCompatibleDC(null_mut());
            let last = SelectObject(dc, bitmap);
            Some(Sheet { dc, bitmap, last, bits, size })
        }
    }
}

impl Drop for Sheet {
    fn drop(&mut self) {
        // SAFETY: they are ours, and nothing uses them any more.
        unsafe {
            SelectObject(self.dc, self.last);
            DeleteDC(self.dc);
            DeleteObject(self.bitmap);
        }
    }
}

/// The rows from the top to the bottom.
fn header(size: SIZE) -> BITMAPINFO {
    // SAFETY: all zeros are a valid value of it.
    let mut info: BITMAPINFO = unsafe { std::mem::zeroed() };
    info.bmiHeader = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: size.cx,
        biHeight: -size.cy,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        ..info.bmiHeader
    };
    info
}

/// Hears what winit does not tell, before winit does.
unsafe extern "system" fn listen(
    window: HWND,
    message: u32,
    first: WPARAM,
    second: LPARAM,
    _: usize,
    piece: usize,
) -> LRESULT {
    let is_plain = [Piece::Start, Piece::Intro].iter().any(|plain| *plain as usize == piece);
    let takes_keys = [Piece::Field, Piece::Menu, Piece::Lesson].iter().any(|takes| *takes as usize == piece);
    let is_eye = piece == Piece::Orb as usize;
    match message {
        // Every window hears it, and one of them is enough. The first one is there on the first start.
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_DPICHANGED if is_eye || is_plain => {
            if let Some(changed) = CHANGED.get() {
                changed(());
            }
        }
        _ => {}
    }
    match message {
        // These have the size of their picture, and get the picture for the next screen when they are there.
        WM_DPICHANGED if !is_plain => 0,
        WM_MOUSEACTIVATE if !is_plain && !takes_keys => MA_NOACTIVATE as LRESULT,
        WM_HOTKEY => {
            let tell = ESCAPES.lock().unwrap_or_else(PoisonError::into_inner).clone();
            if let Some(tell) = tell {
                tell(());
            }
            0
        }
        // SAFETY: with just what we have been given.
        _ => unsafe { DefSubclassProc(window, message, first, second) },
    }
}

pub fn screens(events: &ActiveEventLoop) -> Vec<Screen> {
    let first = events.primary_monitor();
    let mut screens: Vec<(bool, Screen)> = Vec::new();
    for monitor in events.available_monitors() {
        // SAFETY: all zeros are a valid value, and its size is told.
        let mut info: MONITORINFO = unsafe { std::mem::zeroed() };
        info.cbSize = size_of::<MONITORINFO>() as u32;
        // SAFETY: `info` lives and is of the size that it tells.
        if unsafe { GetMonitorInfoW(monitor.hmonitor() as HMONITOR, &mut info) } == 0 {
            continue;
        }
        let rect = |rect: windows_sys::Win32::Foundation::RECT| {
            let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
            Rect::new(rect.left.into(), rect.top.into(), width.into(), height.into())
        };
        let scale = monitor.scale_factor();
        let screen = Screen { whole: rect(info.rcMonitor), area: rect(info.rcWork), unit: scale, dots: scale };
        screens.push((first.as_ref() != Some(&monitor), screen));
    }
    screens.sort_by_key(|(is_other, _)| *is_other);
    screens.into_iter().map(|(_, screen)| screen).collect()
}

/// Where the pointer is in the desktop.
pub fn pointer() -> Option<(f64, f64)> {
    let mut place = POINT { x: 0, y: 0 };
    // SAFETY: `place` lives.
    (unsafe { GetCursorPos(&mut place) } != 0).then(|| (place.x.into(), place.y.into()))
}

/// Whether the click that has just been told comes from the engine and not from the person. The engine either moves the real
/// mouse and marks what it does, or sends a click to the window alone, and then the button is not down.
pub fn is_own_click() -> bool {
    // SAFETY: plain questions about the message of this moment.
    let (extra, left, right) =
        unsafe { (GetMessageExtraInfo(), GetKeyState(VK_LBUTTON.into()), GetKeyState(VK_RBUTTON.into())) };
    extra == ENGINE || (left >= 0 && right >= 0)
}

pub fn taste() -> Taste {
    let number = |name: &str| -> Option<u32> {
        let path = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
        let (mut value, mut size) = (0u32, 4u32);
        // SAFETY: the names end with a zero, and the value has the room that is told.
        let problem = unsafe {
            let to = (&raw mut value).cast::<c_void>();
            let kind = RRF_RT_REG_DWORD;
            RegGetValueW(HKEY_CURRENT_USER, path.as_ptr(), wide(name).as_ptr(), kind, null_mut(), to, &mut size)
        };
        (problem == 0).then_some(value)
    };
    // SAFETY: each question gets the room for its answer, with its size where it is asked for.
    let (contrast, moves) = unsafe {
        let mut contrast: HIGHCONTRASTW = std::mem::zeroed();
        contrast.cbSize = size_of::<HIGHCONTRASTW>() as u32;
        SystemParametersInfoW(SPI_GETHIGHCONTRAST, contrast.cbSize, (&raw mut contrast).cast(), 0);
        let mut moves = 1i32;
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut moves).cast(), 0);
        (contrast.dwFlags & HCF_HIGHCONTRASTON != 0, moves != 0)
    };
    Taste {
        dark: number("AppsUseLightTheme") == Some(0),
        contrast,
        opaque: number("EnableTransparency") == Some(0),
        calm: !moves,
    }
}

pub fn double_click() -> Duration {
    // SAFETY: a plain question.
    Duration::from_millis(unsafe { GetDoubleClickTime() }.into())
}

/// The program that is open already may come to the front, although the person has started this one. Windows allows that only
/// to the program that was started last, which can pass it on.
pub fn let_the_other_forward() {
    // SAFETY: a plain call.
    unsafe { AllowSetForegroundWindow(ASFW_ANY) };
}

/// Tells when a screen has come, gone or changed, or the system looks different.
pub fn watch(tell: Tell<()>) {
    let _ = CHANGED.set(tell);
}

/// How high the main screen is, in centimetres, as it says itself.
pub fn height() -> Option<f64> {
    // SAFETY: the device of the main screen goes back at once.
    let millimetres = unsafe {
        let dc = GetDC(null_mut());
        let height = GetDeviceCaps(dc, VERTSIZE as i32);
        ReleaseDC(null_mut(), dc);
        height
    };
    (millimetres > 0).then(|| f64::from(millimetres) / 10.0)
}

pub fn is_wayland() -> bool {
    false
}

/// Tells of Esc wherever the keyboard is, until this is called with None. The dark window asks Windows for the key.
pub fn hold_escape(tell: Option<Tell<()>>) {
    *ESCAPES.lock().unwrap_or_else(PoisonError::into_inner) = tell;
}

pub fn visit(site: &str) {
    if is_page(site) {
        open(site);
    }
}

pub fn camera_settings() {
    open("ms-settings:privacy-webcam");
}

fn open(place: &str) {
    // SAFETY: the texts end with a zero and live through the call.
    unsafe {
        ShellExecuteW(null_mut(), wide("open").as_ptr(), wide(place).as_ptr(), null(), null(), SW_SHOWNORMAL);
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

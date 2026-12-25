//! When the owner of a Windows computer last used the mouse or keyboard, and how often they pressed something. Windows
//! counts what a program sends as if a person had done it, so the events are told apart here: nobody listens unless the
//! agent acts, no event is held up, and which key it was is never looked at.

use crate::hub::lock;
use std::mem::{size_of, zeroed};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::Input::{
    GetRawInputData, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RID_INPUT, RIDEV_INPUTSINK, RIDEV_REMOVE,
    RIM_TYPEKEYBOARD, RIM_TYPEMOUSE, RegisterRawInputDevices,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, GetMessageW, HWND_MESSAGE, MSG, RI_KEY_BREAK, SetTimer,
    WINDOW_EX_STYLE, WINDOW_STYLE, WM_INPUT, WM_TIMER,
};
use windows::core::w;

/// Every event that this program sends says so with this number. It is the one that enigo writes.
pub const OURS: usize = 100;
/// How long an event that names neither a device nor a number can be one of ours after we sent something.
const ARRIVES: u32 = 60;
/// How long to go on listening after the last question.
const IDLE: Duration = Duration::from_secs(5);
/// How long the listener may take to begin.
const BEGIN: Duration = Duration::from_millis(500);
/// The buttons of a mouse going down, and the first two bits of the fifth, as `usButtonFlags` has them.
const DOWN: u16 = 0x0001 | 0x0004 | 0x0010 | 0x0040 | 0x0100;

struct Watch {
    listens: bool,
    asked: Option<Instant>,
    /// When the owner last did anything.
    owner: Option<Instant>,
}

static WATCH: Mutex<Watch> = Mutex::new(Watch { listens: false, asked: None, owner: None });
static PRESSES: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
/// When this program last sent something, as Windows counts the time.
static SENT: AtomicU32 = AtomicU32::new(0);

/// Right before the agent uses the mouse or keyboard.
pub fn sending() {
    SENT.store(unsafe { GetTickCount() }, Relaxed);
}

pub fn hands_off() -> Duration {
    listen();
    lock(&WATCH).owner.map_or(Duration::MAX, |last| last.elapsed())
}

pub fn presses() -> [u32; 2] {
    listen();
    [PRESSES[super::KEYS].load(Relaxed), PRESSES[super::BUTTONS].load(Relaxed)]
}

/// Listen from now on, if nobody does. What happened before is known only as the time of the last event.
fn listen() {
    let mut watch = lock(&WATCH);
    watch.asked = Some(Instant::now());
    if watch.listens {
        return;
    }
    let before = last_input();
    if watch.owner.is_none_or(|known| before.is_some_and(|before| before > known)) {
        watch.owner = before;
    }
    let (tell, told) = mpsc::channel();
    let begun = std::thread::Builder::new().name("hands".into()).spawn(move || hear(&tell));
    // The listener takes the lock only once events come in.
    watch.listens = begun.is_ok() && told.recv_timeout(BEGIN) == Ok(true);
    if !watch.listens {
        crate::trace(|| "nobody can listen for the owner's hands".into());
    }
}

fn last_input() -> Option<Instant> {
    let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    let known = unsafe { GetLastInputInfo(&mut last) }.as_bool();
    let ago = unsafe { GetTickCount() }.wrapping_sub(last.dwTime);
    known.then(|| Instant::now().checked_sub(Duration::from_millis(ago.into())))?
}

/// The mouse and the keyboard, by the numbers of the USB standard.
fn devices(flags: windows::Win32::UI::Input::RAWINPUTDEVICE_FLAGS, window: HWND) -> [RAWINPUTDEVICE; 2] {
    [2, 6].map(|usage| RAWINPUTDEVICE { usUsagePage: 1, usUsage: usage, dwFlags: flags, hwndTarget: window })
}

fn hear(tell: &mpsc::Sender<bool>) {
    let size = size_of::<RAWINPUTDEVICE>() as u32;
    let window = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("STATIC"),
            None,
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            None,
            None,
        )
    };
    let Ok(window) = window else {
        let _ = tell.send(false);
        return;
    };
    let begun = unsafe { RegisterRawInputDevices(&devices(RIDEV_INPUTSINK, window), size) }.is_ok();
    unsafe { SetTimer(Some(window), 1, 1000, None) };
    let _ = tell.send(begun);
    let mut message = MSG::default();
    while begun && unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        match message.message {
            WM_INPUT => notice(HRAWINPUT(message.lParam.0 as *mut _)),
            WM_TIMER => {
                let mut watch = lock(&WATCH);
                if watch.asked.is_none_or(|asked| asked.elapsed() > IDLE) {
                    watch.listens = false;
                    // Still with the lock, so that the next listener registers after this one is gone.
                    let _ = unsafe { RegisterRawInputDevices(&devices(RIDEV_REMOVE, HWND::default()), size) };
                    break;
                }
            }
            _ => {}
        }
        unsafe { DispatchMessageW(&message) };
    }
    let _ = unsafe { DestroyWindow(window) };
}

fn notice(event: HRAWINPUT) {
    let mut input: RAWINPUT = unsafe { zeroed() };
    let mut size = size_of::<RAWINPUT>() as u32;
    let into = (&raw mut input).cast();
    let read = unsafe { GetRawInputData(event, RID_INPUT, Some(into), &mut size, size_of::<RAWINPUTHEADER>() as u32) };
    if read == 0 || read == u32::MAX {
        return;
    }
    // SAFETY: the header says which of the parts Windows wrote.
    let (kind, down, mark) = unsafe {
        if input.header.dwType == RIM_TYPEKEYBOARD.0 {
            let key = input.data.keyboard;
            (super::KEYS, u32::from(key.Flags) & RI_KEY_BREAK == 0, key.ExtraInformation)
        } else if input.header.dwType == RIM_TYPEMOUSE.0 {
            let mouse = input.data.mouse;
            (super::BUTTONS, mouse.Anonymous.Anonymous.usButtonFlags & DOWN != 0, mouse.ulExtraInformation)
        } else {
            return;
        }
    };
    // The number may get lost on the way. Then what comes from no device right after we sent something is ours.
    let just_sent = unsafe { GetTickCount() }.wrapping_sub(SENT.load(Relaxed)) < ARRIVES;
    if mark as usize == OURS || input.header.hDevice.is_invalid() && just_sent {
        return;
    }
    lock(&WATCH).owner = Some(Instant::now());
    PRESSES[kind].fetch_add(u32::from(down), Relaxed);
}

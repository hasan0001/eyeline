//! When the owner of a Linux computer last used the mouse or keyboard, and how often they pressed something. The X server
//! tells what the agent sends apart from what comes from a real device. Nobody listens unless the agent acts, and which
//! key it was is never looked at.

use crate::hub::lock;
use crate::x11::{self, X, wait_for, x};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::screensaver::ConnectionExt as _;
use x11rb::protocol::xinput::{ConnectionExt as _, Device, EventMask, XIEventMask};

/// How long an event from the test extension can be one of ours after we sent something. Programs that show this desktop
/// to a person far away send theirs through it too.
const ARRIVES: Duration = Duration::from_millis(60);
/// How long to go on listening after the last question.
const IDLE: Duration = Duration::from_secs(5);

struct Watch {
    listens: bool,
    asked: Option<Instant>,
    /// When the owner last did anything.
    owner: Option<Instant>,
}

static WATCH: Mutex<Watch> = Mutex::new(Watch { listens: false, asked: None, owner: None });
static PRESSES: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
/// When this program last sent something.
static SENT: Mutex<Option<Instant>> = Mutex::new(None);

/// Right before the agent uses the mouse or keyboard.
pub fn sending() {
    *lock(&SENT) = Some(Instant::now());
}

/// How long ago the owner last used the mouse or keyboard. In a Wayland session nobody tells: the longest time stands for
/// that.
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
    if x11::is_wayland() {
        return;
    }
    let mut watch = lock(&WATCH);
    watch.asked = Some(Instant::now());
    if watch.listens {
        return;
    }
    let before = last_input();
    if watch.owner.is_none_or(|known| before.is_some_and(|before| before > known)) {
        watch.owner = before;
    }
    let begun = begin().map_err(|e| e.to_string()).and_then(|(x, ours)| {
        let run = move || hear(&x, &ours);
        std::thread::Builder::new().name("hands".into()).spawn(run).map_err(|e| e.to_string())
    });
    watch.listens = begun.is_ok();
    if let Err(e) = begun {
        crate::trace(|| format!("nobody can listen for the owner's hands ({e})"));
    }
}

fn last_input() -> Option<Instant> {
    let x = x().ok()?;
    let ago = x.to.screensaver_query_info(x.root).ok()?.reply().ok()?.ms_since_user_input;
    Instant::now().checked_sub(Duration::from_millis(ago.into()))
}

/// A connection that hears of every press and move, and the numbers of the devices that programs send with.
fn begin() -> Result<(X, Vec<u16>), Box<dyn std::error::Error>> {
    let x = x11::open()?;
    x.to.xinput_xi_query_version(2, 2)?.reply()?;
    let all = x.to.xinput_xi_query_device(Device::ALL)?.reply()?.infos;
    let ours = all.iter().filter(|device| device.name.windows(5).any(|part| part == b"XTEST"));
    let ours = ours.map(|device| device.deviceid).collect();
    let mask = XIEventMask::RAW_KEY_PRESS
        | XIEventMask::RAW_KEY_RELEASE
        | XIEventMask::RAW_BUTTON_PRESS
        | XIEventMask::RAW_BUTTON_RELEASE
        | XIEventMask::RAW_MOTION
        | XIEventMask::RAW_TOUCH_BEGIN
        | XIEventMask::RAW_TOUCH_UPDATE
        | XIEventMask::RAW_TOUCH_END;
    let wanted = EventMask { deviceid: Device::ALL_MASTER.into(), mask: vec![mask] };
    x.to.xinput_xi_select_events(x.root, &[wanted])?.check()?;
    Ok((x, ours))
}

fn hear(x: &X, ours: &[u16]) {
    loop {
        loop {
            let event = match x.to.poll_for_event() {
                Ok(Some(event)) => event,
                Ok(None) => break,
                Err(_) => {
                    lock(&WATCH).listens = false;
                    return;
                }
            };
            // The number of the device, and which of the two counters it is for.
            let (from, pressed) = match event {
                Event::XinputRawKeyPress(e) => (e.sourceid, Some(super::KEYS)),
                Event::XinputRawKeyRelease(e) => (e.sourceid, None),
                Event::XinputRawButtonPress(e) => (e.sourceid, Some(super::BUTTONS)),
                Event::XinputRawButtonRelease(e) => (e.sourceid, None),
                Event::XinputRawMotion(e) => (e.sourceid, None),
                Event::XinputRawTouchBegin(e) => (e.sourceid, Some(super::BUTTONS)),
                Event::XinputRawTouchUpdate(e) => (e.sourceid, None),
                Event::XinputRawTouchEnd(e) => (e.sourceid, None),
                _ => continue,
            };
            let just_sent = lock(&SENT).is_some_and(|sent| sent.elapsed() < ARRIVES);
            if ours.contains(&from) && just_sent {
                continue;
            }
            lock(&WATCH).owner = Some(Instant::now());
            if let Some(kind) = pressed {
                PRESSES[kind].fetch_add(1, Relaxed);
            }
        }
        wait_for(x.to.stream(), Duration::from_secs(1));
        let mut watch = lock(&WATCH);
        if watch.asked.is_none_or(|asked| asked.elapsed() > IDLE) {
            watch.listens = false;
            return;
        }
    }
}

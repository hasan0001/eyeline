//! The real mouse and keyboard of a session with an X server. Its own test extension takes the events. In a Wayland
//! session there are none for this program, and whoever asks for them is told so.

use super::{Button, Modifier};
use crate::x11::layout::{ALT, CONTROL, Layout, PLAY, SHIFT, SUPER, TAB, named, number};
use crate::x11::{self, X, x};
use std::collections::VecDeque;
use std::thread::sleep;
use std::time::Duration;
use x11rb::protocol::xproto::{
    BUTTON_PRESS_EVENT, BUTTON_RELEASE_EVENT, KEY_PRESS_EVENT, KEY_RELEASE_EVENT, MOTION_NOTIFY_EVENT,
};

/// How long the apps get to notice that a key gives another character now.
const NOTICED: Duration = Duration::from_millis(12);

pub struct Driver {
    /// None in a Wayland session.
    server: Option<&'static X>,
    layout: Layout,
    /// Keys that the keyboard does not have, and the characters that they give for now. The oldest is given away first.
    lent: VecDeque<(u8, u32)>,
    /// Modifier keys that are down.
    held: Vec<Modifier>,
}

fn modifier(m: Modifier) -> u32 {
    match m {
        Modifier::Ctrl => CONTROL,
        Modifier::Shift => SHIFT,
        Modifier::Alt => ALT,
        Modifier::Meta => SUPER,
    }
}

impl Driver {
    pub fn new() -> Result<Driver, String> {
        let server = if x11::is_wayland() { None } else { Some(x()?) };
        let layout = server.map_or_else(|| Ok(Layout::default()), X::layout)?;
        let lent = layout.free().into_iter().take(8).map(|key| (key, 0)).collect();
        Ok(Driver { server, layout, lent, held: Vec::new() })
    }

    fn x(&self) -> Result<&'static X, String> {
        self.server.ok_or_else(|| x11::WAYLAND.into())
    }

    pub fn scroll(&mut self, dx: i32, dy: i32) -> Result<(), String> {
        // A notch of the wheel is a click with a button of its own.
        for (steps, back, on) in [(dy, 4, 5), (dx, 6, 7)] {
            let button = if steps < 0 { back } else { on };
            for _ in 0..steps.unsigned_abs() {
                self.x()?.send(BUTTON_PRESS_EVENT, button, (0, 0))?;
                self.x()?.send(BUTTON_RELEASE_EVENT, button, (0, 0))?;
            }
        }
        Ok(())
    }

    /// Press a key.
    pub fn key(&mut self, name: &str, _pid: u32) -> Result<(), String> {
        let key = match Modifier::try_from(name.to_string()) {
            Ok(m) if name.chars().count() > 1 => modifier(m),
            _ => named(name).ok_or_else(|| format!("unknown key {name:?}"))?,
        };
        self.press_and_release(key)
    }

    /// The media key. The system gives it to whatever plays, not to the app that has the keyboard.
    pub fn play_pause(&mut self) -> Result<(), String> {
        self.press_and_release(PLAY)
    }

    pub fn hold(&mut self, modifiers: &[Modifier]) -> Result<(), String> {
        for m in modifiers {
            self.x()?.send(KEY_PRESS_EVENT, self.fixed(modifier(*m))?, (0, 0))?;
            self.held.push(*m);
        }
        Ok(())
    }

    pub fn let_go(&mut self) -> Result<(), String> {
        let mut result = Ok(());
        while let Some(m) = self.held.pop() {
            result = result.and(self.fixed(modifier(m)).and_then(|key| self.x()?.send(KEY_RELEASE_EVENT, key, (0, 0))));
        }
        result
    }

    /// In a Wayland session nobody tells where the pointer is. It seems to stand still there, and nothing here can move it.
    pub fn location(&self) -> Result<(i32, i32), String> {
        let Some(x) = self.server else { return Ok((0, 0)) };
        x.pointer().ok_or_else(|| "the X server does not say where the pointer is".into())
    }

    /// Type a piece of text. The keys go to the window in front.
    pub fn text(&mut self, text: &str, _pid: u32) -> Result<(), String> {
        // The owner may have gone to another keyboard layout, or switched on the capitals.
        self.layout = self.x()?.layout()?;
        text.replace("\r\n", "\n").chars().try_for_each(|c| self.press_and_release(number(c)))
    }

    pub fn goto(&mut self, x: f64, y: f64) -> Result<(), String> {
        let at = (x.round() as i16, y.round() as i16);
        self.x()?.send(MOTION_NOTIFY_EVENT, 0, at)
    }

    pub fn press(&mut self, button: Button, _nth: u32) -> Result<(), String> {
        self.x()?.send(BUTTON_PRESS_EVENT, button_number(button), (0, 0))
    }

    pub fn release(&mut self, button: Button, _nth: u32) -> Result<(), String> {
        self.x()?.send(BUTTON_RELEASE_EVENT, button_number(button), (0, 0))
    }

    /// A key that every keyboard has.
    fn fixed(&self, number: u32) -> Result<u8, String> {
        let known = Layout { group: 0, caps_lock: false, ..self.layout.clone() }.key(number);
        known.map(|(key, _)| key).ok_or_else(|| format!("this keyboard has no key {number:#x}"))
    }

    fn press_and_release(&mut self, number: u32) -> Result<(), String> {
        let (key, shift) = match self.layout.key(number) {
            // With Shift held, Tab is a key of another name.
            Some(there) if number != TAB => there,
            Some((key, _)) => (key, false),
            None => (self.borrow(number)?, false),
        };
        let shift = if shift && !self.held.contains(&Modifier::Shift) { Some(self.fixed(SHIFT)?) } else { None };
        if let Some(shift) = shift {
            self.x()?.send(KEY_PRESS_EVENT, shift, (0, 0))?;
        }
        let pressed = self.x()?.send(KEY_PRESS_EVENT, key, (0, 0));
        // What went down has to come up again, whatever happened in between.
        let done = pressed.and(self.x()?.send(KEY_RELEASE_EVENT, key, (0, 0)));
        done.and(shift.map_or(Ok(()), |shift| self.x()?.send(KEY_RELEASE_EVENT, shift, (0, 0))))
    }

    /// Have a key that is not there give this character.
    fn borrow(&mut self, number: u32) -> Result<u8, String> {
        if let Some((key, _)) = self.lent.iter().find(|(_, gives)| *gives == number) {
            return Ok(*key);
        }
        let (key, _) = self.lent.pop_front().ok_or("this keyboard has no key left for a character that it lacks")?;
        self.lent.push_back((key, number));
        self.x()?.lend(key, number)?;
        sleep(NOTICED);
        Ok(key)
    }
}

impl Drop for Driver {
    fn drop(&mut self) {
        let Some(x) = self.server else { return };
        for (key, _) in self.lent.iter().filter(|(_, gives)| *gives != 0) {
            let _ = x.lend(*key, 0);
        }
    }
}

fn button_number(b: Button) -> u8 {
    match b {
        Button::Left => 1,
        Button::Middle => 2,
        Button::Right => 3,
    }
}

//! The real mouse and keyboard, through enigo, except for mouse buttons and moves on macOS.

use super::{Button, Modifier};
use crate::apps::sending;
#[cfg(not(target_os = "macos"))]
use enigo::{Axis, Mouse};
use enigo::{Direction, Enigo, Key, Keyboard, Settings};
#[cfg(target_os = "macos")]
use objc2_core_foundation::{CFRetained, CGPoint};
#[cfg(target_os = "macos")]
use objc2_core_graphics::{
    CGAssociateMouseAndMouseCursorPosition, CGEvent, CGEventFlags, CGEventTapLocation, CGWarpMouseCursorPosition,
};

pub struct Driver {
    enigo: Enigo,
    /// Modifier keys that are down.
    held: Vec<Modifier>,
    #[cfg(target_os = "macos")]
    pointer: super::pointer::Pointer,
}

fn modifier(m: Modifier) -> Key {
    match m {
        Modifier::Ctrl => Key::Control,
        Modifier::Shift => Key::Shift,
        Modifier::Alt => Key::Alt,
        Modifier::Meta => Key::Meta,
    }
}

fn key(name: &str) -> Result<Key, String> {
    let lower = name.to_ascii_lowercase();
    let f_number = lower.strip_prefix('f').and_then(|n| n.parse::<u8>().ok());
    Ok(match (lower.as_str(), f_number) {
        ("enter" | "return", _) => Key::Return,
        ("tab", _) => Key::Tab,
        ("escape" | "esc", _) => Key::Escape,
        ("backspace", _) => Key::Backspace,
        ("delete" | "del", _) => Key::Delete,
        ("space", _) => Key::Space,
        ("up", _) => Key::UpArrow,
        ("down", _) => Key::DownArrow,
        ("left", _) => Key::LeftArrow,
        ("right", _) => Key::RightArrow,
        ("home", _) => Key::Home,
        ("end", _) => Key::End,
        ("pageup", _) => Key::PageUp,
        ("pagedown", _) => Key::PageDown,
        (_, Some(1)) => Key::F1,
        (_, Some(2)) => Key::F2,
        (_, Some(3)) => Key::F3,
        (_, Some(4)) => Key::F4,
        (_, Some(5)) => Key::F5,
        (_, Some(6)) => Key::F6,
        (_, Some(7)) => Key::F7,
        (_, Some(8)) => Key::F8,
        (_, Some(9)) => Key::F9,
        (_, Some(10)) => Key::F10,
        (_, Some(11)) => Key::F11,
        (_, Some(12)) => Key::F12,
        _ => {
            let mut chars = name.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) => Key::Unicode(c),
                _ => return Modifier::try_from(lower).map(modifier).map_err(|_| format!("unknown key {name:?}")),
            }
        }
    })
}

fn sent(r: Result<(), enigo::InputError>) -> Result<(), String> {
    r.map_err(|e| e.to_string())
}

impl Driver {
    pub fn new() -> Result<Driver, String> {
        // The owner has just allowed input, so let macOS ask for the permission.
        let settings = Settings { open_prompt_to_get_permissions: true, ..Settings::default() };
        let enigo = Enigo::new(&settings).map_err(|e| {
            format!("cannot control input ({e}); on macOS, allow eyeline under Privacy & Security > System & App Protection Override (Accessibility on macOS 15 and older), then try again")
        })?;
        Ok(Driver {
            enigo,
            held: Vec::new(),
            #[cfg(target_os = "macos")]
            pointer: Default::default(),
        })
    }

    #[cfg(target_os = "macos")]
    pub fn scroll(&mut self, dx: i32, dy: i32) -> Result<(), String> {
        post(super::pointer::turned(dx, dy, &self.held)?);
        Ok(())
    }

    #[cfg(not(target_os = "macos"))]
    pub fn scroll(&mut self, dx: i32, dy: i32) -> Result<(), String> {
        sending();
        if dy != 0 {
            sent(self.enigo.scroll(dy, Axis::Vertical))?;
        }
        if dx != 0 {
            sent(self.enigo.scroll(dx, Axis::Horizontal))?;
        }
        Ok(())
    }

    /// Press a key. A character that no key gives is typed into the app with process id `pid`.
    pub fn key(&mut self, name: &str, pid: u32) -> Result<(), String> {
        sending();
        match key(name)? {
            Key::Unicode(c) => self.character(c, pid),
            key => sent(self.enigo.key(key, Direction::Click)),
        }
    }

    /// The media key. The system gives it to whatever plays, not to the app that has the keyboard.
    pub fn play_pause(&mut self) -> Result<(), String> {
        sending();
        sent(self.enigo.key(Key::MediaPlayPause, Direction::Click))
    }

    pub fn hold(&mut self, modifiers: &[Modifier]) -> Result<(), String> {
        for m in modifiers {
            sending();
            sent(self.enigo.key(modifier(*m), Direction::Press))?;
            self.held.push(*m);
        }
        Ok(())
    }

    pub fn let_go(&mut self) -> Result<(), String> {
        let mut result = Ok(());
        for m in self.held.drain(..).rev() {
            sending();
            result = result.and(sent(self.enigo.key(modifier(m), Direction::Release)));
        }
        result
    }
}

#[cfg(not(target_os = "macos"))]
impl Driver {
    pub fn location(&self) -> Result<(i32, i32), String> {
        self.enigo.location().map_err(|e| e.to_string())
    }

    /// Type a piece of text. Windows and Linux send keys only to the window in front.
    pub fn text(&mut self, text: &str, _pid: u32) -> Result<(), String> {
        sending();
        match text {
            "\n" | "\r" | "\r\n" => sent(self.enigo.key(Key::Return, Direction::Click)),
            "\t" => sent(self.enigo.key(Key::Tab, Direction::Click)),
            _ => sent(self.enigo.text(text)),
        }
    }

    #[cfg(not(windows))]
    fn character(&mut self, c: char, _pid: u32) -> Result<(), String> {
        sent(self.enigo.key(Key::Unicode(c), Direction::Click))
    }

    /// Press the key that gives `c`, or the shortcut it makes with the modifiers that are held.
    #[cfg(windows)]
    fn character(&mut self, c: char, pid: u32) -> Result<(), String> {
        let shortcut = self.held.iter().any(|m| *m != Modifier::Shift);
        let Some((key, shift)) = super::keyboard::press_for(c, shortcut) else {
            if shortcut {
                return Err(format!("no key on this keyboard gives {c:?}, so nothing was pressed"));
            }
            return self.text(&c.to_string(), pid);
        };
        let key = Key::Other(key.into());
        if !shift || self.held.contains(&Modifier::Shift) {
            return sent(self.enigo.key(key, Direction::Click));
        }
        let down = sent(self.enigo.key(Key::Shift, Direction::Press));
        let done = down.and_then(|()| sent(self.enigo.key(key, Direction::Click)));
        done.and(sent(self.enigo.key(Key::Shift, Direction::Release)))
    }

    #[cfg(not(windows))]
    pub fn goto(&mut self, x: f64, y: f64) -> Result<(), String> {
        sent(self.enigo.move_mouse(x.round() as i32, y.round() as i32, enigo::Coordinate::Abs))
    }

    #[cfg(windows)]
    pub fn goto(&mut self, x: f64, y: f64) -> Result<(), String> {
        crate::apps::move_pointer(x.round() as i32, y.round() as i32)
    }

    /// Windows and Linux count the clicks themselves.
    pub fn press(&mut self, button: Button, _nth: u32) -> Result<(), String> {
        sending();
        sent(self.enigo.button(enigo_button(button), Direction::Press))
    }

    pub fn release(&mut self, button: Button, _nth: u32) -> Result<(), String> {
        sending();
        sent(self.enigo.button(enigo_button(button), Direction::Release))
    }
}

#[cfg(not(target_os = "macos"))]
fn enigo_button(b: Button) -> enigo::Button {
    match b {
        Button::Left => enigo::Button::Left,
        Button::Right => enigo::Button::Right,
        Button::Middle => enigo::Button::Middle,
    }
}

#[cfg(target_os = "macos")]
impl Driver {
    /// Asked anew each time. enigo measures from the display that was the main one when it started.
    pub fn location(&self) -> Result<(i32, i32), String> {
        let now = CGEvent::new(None).ok_or("macOS does not say where the cursor is")?;
        let at = CGEvent::location(Some(&now));
        Ok((at.x as i32, at.y as i32))
    }

    /// Type a piece of text into the app with this process id, wherever the keyboard is by the time the keys arrive: another
    /// app may come forward right after the check that this one is in front.
    pub fn text(&mut self, text: &str, pid: u32) -> Result<(), String> {
        match text {
            "\n" | "\r" | "\r\n" => type_into(pid, RETURN, ""),
            "\t" => type_into(pid, TAB, ""),
            _ => type_into(pid, 0, text),
        }
    }

    /// Press the key that gives `c`, or the shortcut it makes with the modifiers that are held.
    fn character(&mut self, c: char, pid: u32) -> Result<(), String> {
        let shortcut = self.held.iter().any(|m| *m != Modifier::Shift);
        let Some(press) = super::keys::press_for(c, shortcut, self.held.contains(&Modifier::Meta)) else {
            if shortcut {
                return Err(format!("no key on this keyboard gives {c:?}, so nothing was pressed"));
            }
            return self.text(&c.to_string(), pid);
        };
        if !press.shift || self.held.contains(&Modifier::Shift) {
            return sent(self.enigo.raw(press.code, Direction::Click));
        }
        let down = sent(self.enigo.key(Key::Shift, Direction::Press));
        let done = down.and_then(|()| sent(self.enigo.raw(press.code, Direction::Click)));
        std::thread::sleep(super::KEYS_SETTLE);
        done.and(sent(self.enigo.key(Key::Shift, Direction::Release)))
    }

    pub fn goto(&mut self, x: f64, y: f64) -> Result<(), String> {
        let (tx, ty) = (x.round() as i32, y.round() as i32);
        let from = self.location()?;
        // Recent macOS ignores posted mouse-move events for the cursor position, so set
        // the position directly, then post the move so apps still see hover and drags.
        CGWarpMouseCursorPosition(CGPoint { x: tx as f64, y: ty as f64 });
        // After a warp macOS ignores the owner's mouse for a quarter of a second, in which they could not take over.
        CGAssociateMouseAndMouseCursorPosition(true);
        post(self.pointer.moved(from, (tx, ty), &self.held)?);
        // macOS can drop posted pointer events without an error (for example when eyeline may only
        // control chosen apps). Check the cursor arrived, so a click or scroll never lands elsewhere.
        for _ in 0..10 {
            let (cx, cy) = self.location()?;
            if (cx - tx).abs() <= 2 && (cy - ty).abs() <= 2 {
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        Err("macOS did not move the pointer, so nothing was clicked; give eyeline full control under \
             Privacy & Security > System & App Protection Override (Override System Protections)"
            .into())
    }

    pub fn press(&mut self, button: Button, nth: u32) -> Result<(), String> {
        post(self.pointer.pressed(button, nth, &self.held)?);
        Ok(())
    }

    pub fn release(&mut self, button: Button, nth: u32) -> Result<(), String> {
        post(self.pointer.released(button, nth, &self.held)?);
        Ok(())
    }
}

/// Key codes that are the same on every keyboard layout.
#[cfg(target_os = "macos")]
const RETURN: u16 = 36;
#[cfg(target_os = "macos")]
const TAB: u16 = 48;

/// One press of a key in the app with this process id. `text`, if there is any, is what the key gives.
#[cfg(target_os = "macos")]
fn type_into(pid: u32, key: u16, text: &str) -> Result<(), String> {
    let units: Vec<u16> = text.encode_utf16().collect();
    for down in [true, false] {
        let event = CGEvent::new_keyboard_event(None, key, down).ok_or("macOS did not make a key event")?;
        if !units.is_empty() {
            // SAFETY: the pointer and the length belong to `units`, and macOS copies them.
            unsafe { CGEvent::keyboard_set_unicode_string(Some(&event), units.len() as _, units.as_ptr()) };
        }
        // Without the modifier keys that the owner may be holding.
        CGEvent::set_flags(Some(&event), CGEventFlags(0));
        CGEvent::post_to_pid(pid as i32, Some(&event));
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn post(event: CFRetained<CGEvent>) {
    CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&event));
}

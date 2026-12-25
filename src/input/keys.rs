//! Which key gives a character on the owner's keyboard layout. enigo answers "the A key" for a character it does
//! not find, so on a Russian or Greek layout every shortcut would become Cmd+A.

use std::ffi::{c_ulong, c_void};
use std::ptr::null;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Press {
    pub code: u16,
    pub shift: bool,
}

/// The keys that are in the same place on every layout, and write nothing.
const NAMED: [(&str, u16); 27] = [
    ("enter", 36),
    ("tab", 48),
    ("space", 49),
    ("backspace", 51),
    ("escape", 53),
    ("home", 115),
    ("pageup", 116),
    ("delete", 117),
    ("end", 119),
    ("pagedown", 121),
    ("left", 123),
    ("right", 124),
    ("down", 125),
    ("up", 126),
    ("f1", 122),
    ("f2", 120),
    ("f3", 99),
    ("f4", 118),
    ("f5", 96),
    ("f6", 97),
    ("f7", 98),
    ("f8", 100),
    ("f9", 101),
    ("f10", 109),
    ("f11", 103),
    ("f12", 111),
    ("help", 114),
];

pub fn code(name: &str) -> Option<u16> {
    let name = crate::quiet::menu::key_name(name);
    NAMED.iter().find(|(known, _)| *known == name).map(|(_, code)| *code)
}

pub fn name(code: u16) -> Option<&'static str> {
    NAMED.iter().find(|(_, known)| *known == code).map(|(name, _)| *name)
}

/// `cmdKey` and `shiftKey` as UCKeyTranslate takes them.
const CMD: u32 = 1;
const SHIFT: u32 = 2;
const DISPLAY: u16 = 3;
const NO_DEAD_KEYS: u32 = 1;

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    static kTISPropertyUnicodeKeyLayoutData: *const c_void;
    fn TISCopyCurrentKeyboardLayoutInputSource() -> *const c_void;
    fn TISCopyCurrentASCIICapableKeyboardLayoutInputSource() -> *const c_void;
    fn TISGetInputSourceProperty(source: *const c_void, property: *const c_void) -> *const c_void;
    fn LMGetKbdType() -> u8;
    fn UCKeyTranslate(
        layout: *const u8,
        code: u16,
        action: u16,
        modifiers: u32,
        keyboard: u32,
        options: u32,
        dead_keys: *mut u32,
        room: c_ulong,
        length: *mut c_ulong,
        text: *mut u16,
    ) -> i32;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFDataGetBytePtr(data: *const c_void) -> *const u8;
    fn CFRelease(object: *const c_void);
}

struct Layout {
    source: *const c_void,
    data: *const u8,
}

impl Layout {
    /// The layout the owner types with.
    fn current() -> Option<Layout> {
        Layout::of(unsafe { TISCopyCurrentKeyboardLayoutInputSource() })
    }

    /// The one with Latin letters that macOS itself uses for shortcuts next to a layout without them.
    fn latin() -> Option<Layout> {
        Layout::of(unsafe { TISCopyCurrentASCIICapableKeyboardLayoutInputSource() })
    }

    fn of(source: *const c_void) -> Option<Layout> {
        if source.is_null() {
            return None;
        }
        let mut layout = Layout { source, data: null() };
        let data = unsafe { TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData) };
        layout.data = if data.is_null() { null() } else { unsafe { CFDataGetBytePtr(data) } };
        (!layout.data.is_null()).then_some(layout)
    }

    fn gives(&self, code: u16, modifiers: u32) -> Option<String> {
        let (mut dead, mut length, mut text) = (0, 0, [0u16; 4]);
        let status = unsafe {
            let keyboard = LMGetKbdType().into();
            UCKeyTranslate(
                self.data,
                code,
                DISPLAY,
                modifiers,
                keyboard,
                NO_DEAD_KEYS,
                &mut dead,
                4,
                &mut length,
                text.as_mut_ptr(),
            )
        };
        (status == 0).then(|| String::from_utf16_lossy(&text[..(length as usize).min(4)]))
    }
}

impl Drop for Layout {
    fn drop(&mut self) {
        unsafe { CFRelease(self.source) };
    }
}

/// The key for `c`. With `shortcut`, other modifiers are held, `cmd` among them if set.
pub fn press_for(c: char, shortcut: bool, cmd: bool) -> Option<Press> {
    let mine = Layout::current();
    let on = |layout: &Option<Layout>, c, held| {
        layout
            .as_ref()
            .and_then(|layout| find(c, |code, shift| layout.gives(code, held | if shift { SHIFT } else { 0 })))
    };
    if !shortcut {
        return on(&mine, c, 0);
    }
    // Cmd+C means the C key without Shift, as every menu writes it.
    let c = c.to_lowercase().next().unwrap_or(c);
    // Some layouts change with Cmd held: a Russian one then has Latin letters.
    let changed = if cmd { on(&mine, c, CMD) } else { None };
    changed.or_else(|| on(&mine, c, 0)).or_else(|| on(&Layout::latin(), c, 0))
}

fn find(c: char, gives: impl Fn(u16, bool) -> Option<String>) -> Option<Press> {
    let wanted = c.to_string();
    // The keys that write something, without the number pad: 93 and 94 are on Japanese keyboards only.
    let mut presses =
        [false, true].into_iter().flat_map(|shift| (0..=50).chain([93, 94]).map(move |code| (code, shift)));
    presses
        .find(|(code, shift)| gives(*code, *shift).as_deref() == Some(&wanted))
        .map(|(code, shift)| Press { code, shift })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_character_is_found_with_or_without_shift_or_not_at_all() {
        // Two keys of a made-up layout.
        let gives = |code: u16, shift: bool| match (code, shift) {
            (0, false) => Some("ф".to_string()),
            (44, false) => Some("/".into()),
            (44, true) => Some("?".into()),
            _ => None,
        };
        assert_eq!(find('ф', gives), Some(Press { code: 0, shift: false }));
        assert_eq!(find('?', gives), Some(Press { code: 44, shift: true }));
        assert_eq!(find('c', gives), None);
    }

    /// Only looks keys up; none is pressed.
    #[test]
    fn a_shortcut_has_its_own_key_on_whatever_layout_this_computer_uses() {
        let key = |c| press_for(c, true, true).unwrap_or_else(|| panic!("no key for {c}"));
        for c in ['c', 'v', 'z', 's', 'w'] {
            assert_ne!(key(c).code, key('a').code, "Cmd+{c}");
            assert_eq!(key(c), key(c.to_ascii_uppercase()));
            assert!(!key(c).shift);
        }
        assert_eq!(press_for('\u{1F600}', true, false), None);
    }
}

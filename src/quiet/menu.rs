//! Shortcuts by way of the menu item that has them. Keys sent to an app in the background never reach its menus.

use super::desk::{self, Node};
use crate::input::Modifier;
use std::time::{Duration, Instant};

/// How long the menus of an app are remembered before a key that none of them has is looked for again.
const FRESH: Duration = Duration::from_secs(5);
/// No app has more items than this, and a broken one could seem to have no end.
const MOST: usize = 4000;
/// How many apps are remembered.
const APPS: usize = 8;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shortcut {
    pub key: String,
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
    pub meta: bool,
}

impl Shortcut {
    pub fn new(key: &str, modifiers: &[Modifier]) -> Shortcut {
        let held = |m| modifiers.contains(&m);
        Shortcut {
            key: key_name(key),
            shift: held(Modifier::Shift),
            alt: held(Modifier::Alt),
            ctrl: held(Modifier::Ctrl),
            meta: held(Modifier::Meta),
        }
    }
}

/// Whether a menu may have this key. Letters without a modifier are for typing.
pub fn is_shortcut(key: &str, modifiers: &[Modifier]) -> bool {
    let key = key_name(key);
    let function_key = key.len() > 1 && key.starts_with('f') && key[1..].parse::<u8>().is_ok();
    function_key || modifiers.iter().any(|m| *m != Modifier::Shift)
}

/// One name for each key, whether a client or a menu item writes it.
pub fn key_name(key: &str) -> String {
    let mut chars = key.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        let special = match c {
            ' ' => "space",
            '\r' | '\n' | '\u{3}' => "enter",
            '\t' | '\u{19}' => "tab",
            '\u{1b}' => "escape",
            '\u{8}' | '\u{7f}' => "backspace",
            '\u{f700}' => "up",
            '\u{f701}' => "down",
            '\u{f702}' => "left",
            '\u{f703}' => "right",
            '\u{f728}' => "delete",
            '\u{f729}' => "home",
            '\u{f72b}' => "end",
            '\u{f72c}' => "pageup",
            '\u{f72d}' => "pagedown",
            '\u{f704}'..='\u{f70f}' => return format!("f{}", c as u32 - 0xf703),
            _ => return c.to_lowercase().collect(),
        };
        return special.into();
    }
    let key = key.to_ascii_lowercase();
    match key.as_str() {
        "return" => "enter".into(),
        "esc" => "escape".into(),
        "del" => "delete".into(),
        _ => key,
    }
}

struct Known {
    pid: u32,
    items: Vec<(Shortcut, Node)>,
    read: Instant,
}

#[derive(Default)]
pub struct Menus {
    known: Vec<Known>,
}

impl Menus {
    /// The menu item that has this key now.
    pub fn find(&mut self, pid: u32, key: &str, modifiers: &[Modifier]) -> Option<Node> {
        let wanted = Shortcut::new(key, modifiers);
        let place = self.known.iter().position(|app| app.pid == pid);
        if let Some(app) = place.map(|i| &self.known[i]) {
            let item = app.items.iter().find(|(has, _)| *has == wanted).map(|(_, item)| item.clone());
            // An app changes its menus, so what was remembered has to be true still.
            match item.filter(|item| item.shortcut().as_ref() == Some(&wanted)) {
                Some(item) => return Some(item),
                None if app.read.elapsed() < FRESH => return None,
                None => {}
            }
        }
        if let Some(i) = place {
            self.known.remove(i);
        }
        let items = read(pid);
        let found = items.iter().find(|(has, _)| *has == wanted).map(|(_, item)| item.clone());
        if self.known.len() >= APPS {
            self.known.remove(0);
        }
        self.known.push(Known { pid, items, read: Instant::now() });
        found
    }
}

fn read(pid: u32) -> Vec<(Shortcut, Node)> {
    let mut items = Vec::new();
    let menus = desk::menu_bar(pid).map(|bar| bar.children("AXMenuBar")).unwrap_or_default();
    let mut open: Vec<Node> = menus.into_iter().skip(desk::system_menus()).rev().collect();
    let mut left = MOST;
    while let Some(node) = open.pop() {
        left -= 1;
        if left == 0 {
            break;
        }
        if let Some(shortcut) = node.shortcut() {
            items.push((shortcut, node));
            continue;
        }
        open.extend(node.children("AXMenu").into_iter().rev());
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_has_one_name_however_it_is_written() {
        for (written, name) in [("Return", "enter"), ("\r", "enter"), ("S", "s"), (" ", "space"), ("\u{f704}", "f1")] {
            assert_eq!(key_name(written), name);
        }
        assert_eq!(key_name("\u{f70c}"), "f9");
    }

    #[test]
    fn a_letter_alone_is_text_and_no_shortcut() {
        assert!(!is_shortcut("f", &[]) && !is_shortcut("a", &[Modifier::Shift]) && !is_shortcut("enter", &[]));
        assert!(is_shortcut("F9", &[]) && is_shortcut("c", &[Modifier::Meta]));
    }
}

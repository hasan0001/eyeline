//! A line that the person types into.

use crate::canvas::Canvas;
use crate::look::{Look, fade};
use crate::place::Rect;
use crate::text::{Font, Laid, lay};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

/// A key that means something here. Letters come as text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Enter,
    Escape,
    Backspace,
    Delete,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    Tab,
    /// Together with Ctrl, or with Command on a Mac.
    SelectAll,
    Copy,
    Cut,
    Paste,
}

/// What is held while a key is pressed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Held {
    /// Selects.
    pub shift: bool,
    /// Goes by whole words.
    pub word: bool,
}

/// What has to be done with the clipboard after a key.
#[derive(Clone, Debug, PartialEq)]
pub enum Clip {
    Copy(String),
    Paste,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    text: String,
    cursor: usize,
    /// The other end of what is selected.
    anchor: usize,
    /// What an input method is still writing, and where its cursor is.
    composing: String,
}

impl Line {
    pub fn new(text: &str) -> Line {
        Line { text: text.into(), cursor: text.len(), anchor: text.len(), composing: String::new() }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty() && self.composing.is_empty()
    }

    fn selected(&self) -> Range<usize> {
        self.cursor.min(self.anchor)..self.cursor.max(self.anchor)
    }

    /// Text that has been typed or pasted.
    pub fn write(&mut self, text: &str) {
        // One line only, however many lines somebody pastes.
        let text: String = text.trim_end_matches(['\r', '\n']).replace("\r\n", " ").replace(['\r', '\n', '\t'], " ");
        let text: String = text.chars().filter(|letter| !letter.is_control()).collect();
        let selected = self.selected();
        let start = selected.start;
        self.text.replace_range(selected, &text);
        self.put(start + text.len(), false);
        self.composing.clear();
    }

    pub fn compose(&mut self, text: &str) {
        if !text.is_empty() && !self.selected().is_empty() {
            self.write("");
        }
        self.composing = text.into();
    }

    pub fn press(&mut self, key: Key, held: Held) -> Option<Clip> {
        // An input method has the keys until it is done.
        if !self.composing.is_empty() {
            return None;
        }
        let selected = self.selected();
        let has_selected = !selected.is_empty();
        match key {
            Key::Left if has_selected && !held.shift => self.put(selected.start, false),
            Key::Right if has_selected && !held.shift => self.put(selected.end, false),
            Key::Left => self.put(self.before(held.word), held.shift),
            Key::Right => self.put(self.after(held.word), held.shift),
            Key::Home | Key::Up => self.put(0, held.shift),
            Key::End | Key::Down => self.put(self.text.len(), held.shift),
            Key::Backspace | Key::Delete => {
                if !has_selected {
                    self.anchor = if key == Key::Delete { self.after(held.word) } else { self.before(held.word) };
                }
                self.write("");
            }
            Key::SelectAll => (self.anchor, self.cursor) = (0, self.text.len()),
            Key::Copy if has_selected => return Some(Clip::Copy(self.text[selected].into())),
            Key::Cut if has_selected => {
                let text = self.text[selected].to_string();
                self.write("");
                return Some(Clip::Copy(text));
            }
            Key::Paste => return Some(Clip::Paste),
            Key::Enter | Key::Escape | Key::Tab | Key::Copy | Key::Cut => {}
        }
        None
    }

    fn put(&mut self, cursor: usize, selects: bool) {
        self.cursor = cursor;
        if !selects {
            self.anchor = cursor;
        }
    }

    fn before(&self, word: bool) -> usize {
        let text = &self.text[..self.cursor];
        let start = if word {
            text.split_word_bound_indices().rev().find(|(_, word)| !word.trim().is_empty())
        } else {
            text.grapheme_indices(true).next_back()
        };
        start.map_or(0, |(start, _)| start)
    }

    fn after(&self, word: bool) -> usize {
        let text = &self.text[self.cursor..];
        let step = if word {
            text.split_word_bound_indices().find(|(_, word)| !word.trim().is_empty())
        } else {
            text.grapheme_indices(true).next()
        };
        step.map_or(self.text.len(), |(start, step)| self.cursor + start + step.len())
    }

    /// The pointer is pressed there, or moves while it is pressed. `x` counts from where the words begin to be seen.
    pub fn point(&mut self, x: f64, width: f64, font: Font, selects: bool) {
        let place = lay(&self.text, font, None).at(x + self.sight().slid(width, font).0);
        self.put(place.min(self.text.len()), selects);
    }

    /// Selects the word under the cursor.
    pub fn select_word(&mut self) {
        let word = self
            .text
            .split_word_bound_indices()
            .find(|(start, word)| (*start..=start + word.len()).contains(&self.cursor) && !word.trim().is_empty());
        if let Some((start, word)) = word {
            (self.anchor, self.cursor) = (start, start + word.len());
        }
    }

    pub fn sight(&self) -> LineSight {
        let mut text = self.text.clone();
        text.insert_str(self.cursor, &self.composing);
        let composing = self.cursor..self.cursor + self.composing.len();
        let selected = if composing.is_empty() { self.selected() } else { 0..0 };
        LineSight { text, cursor: composing.end, selected, composing }
    }
}

/// How a line looks.
#[derive(Clone, Debug, PartialEq)]
pub struct LineSight {
    text: String,
    cursor: usize,
    selected: Range<usize>,
    composing: Range<usize>,
}

impl LineSight {
    /// How much of it has gone out at the left, since the cursor is always seen, and where the cursor is.
    fn slid(&self, width: f64, font: Font) -> (f64, f64, Laid) {
        let laid = lay(&self.text, font, None);
        let cursor = laid.place(self.cursor);
        ((cursor + 2.0 - width).max(0.0), cursor, laid)
    }

    /// Where the cursor is, from where the words begin to be seen.
    pub fn cursor(&self, width: f64, font: Font) -> f64 {
        let (gone, cursor, _) = self.slid(width, font);
        cursor - gone
    }

    /// `rect`: where words can be. `hint`: what stands there before anything is typed. `has_keys`: the keys go here.
    pub fn draw(&self, canvas: &mut Canvas, rect: Rect, font: Font, look: Look, hint: &str, has_keys: bool) {
        let top = (rect.height - font.line()) / 2.0;
        let (gone, cursor, laid) = self.slid(rect.width, font);
        // A little wider, so that no letter is cut at its side.
        let part = Rect::new(rect.x - 2.0, rect.y, rect.width + 4.0, rect.height);
        canvas.inside(part, |part| {
            let start = 2.0 - gone;
            if self.text.is_empty() {
                // Not under the cursor.
                part.words(&lay(hint, font, None), (4.0, top), look.quiet);
            }
            if !self.selected.is_empty() {
                let (from, to) = (laid.place(self.selected.start), laid.place(self.selected.end));
                let ground = Rect::new(start + from.min(to), top - 1.0, (to - from).abs(), font.line() + 2.0);
                part.round(ground, 3.0, fade(look.accent, 0.85));
            }
            part.words(&laid, (start, top), look.ink);
            if !self.composing.is_empty() {
                let (from, to) = (laid.place(self.composing.start), laid.place(self.composing.end));
                let below = Rect::new(start + from.min(to), top + font.line(), (to - from).abs(), 1.0);
                part.round(below, 0.0, look.quiet);
            }
            if has_keys && self.selected.is_empty() {
                part.round(Rect::new(start + cursor - 0.75, top, 1.5, font.line()), 0.75, look.ink);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FREE: Held = Held { shift: false, word: false };
    const SHIFT: Held = Held { shift: true, word: false };
    const WORD: Held = Held { shift: false, word: true };

    fn typed(text: &str, keys: &[(Key, Held)]) -> Line {
        let mut line = Line::default();
        line.write(text);
        for (key, held) in keys {
            line.press(*key, *held);
        }
        line
    }

    #[test]
    fn letters_go_where_the_cursor_is() {
        let mut line = typed("Helo", &[(Key::Left, FREE)]);
        line.write("l");
        assert_eq!(line.text(), "Hello");
        line.press(Key::Home, FREE);
        line.write("Oh. ");
        assert_eq!(line.text(), "Oh. Hello");
    }

    #[test]
    fn a_whole_letter_goes_at_once() {
        for (text, left) in [("Zoë", "Zo"), ("ja 👩‍👩‍👧", "ja "), ("নমস্তে", "নমস্")] {
            let line = typed(text, &[(Key::Backspace, FREE)]);
            assert!(line.text().len() < text.len() && text.starts_with(line.text()), "{text}: {}", line.text());
            if text != "নমস্তে" {
                assert_eq!(line.text(), left);
            }
        }
    }

    #[test]
    fn words_go_at_once_when_asked() {
        assert_eq!(typed("open the invoice", &[(Key::Backspace, WORD)]).text(), "open the ");
        assert_eq!(typed("open the invoice ", &[(Key::Backspace, WORD)]).text(), "open the ");
        let keys = [(Key::Home, FREE), (Key::Right, WORD), (Key::Delete, WORD)];
        assert_eq!(typed("open the invoice", &keys).text(), "open invoice");
    }

    #[test]
    fn what_is_selected_is_replaced() {
        let mut line = typed("Call Anna", &[(Key::Left, Held { shift: true, word: true })]);
        assert_eq!(line.press(Key::Copy, FREE), Some(Clip::Copy("Anna".into())));
        line.write("Ben");
        assert_eq!(line.text(), "Call Ben");
        line.press(Key::SelectAll, FREE);
        assert_eq!(line.press(Key::Cut, FREE), Some(Clip::Copy("Call Ben".into())));
        assert_eq!(line.press(Key::Copy, FREE), None);
        assert!(line.is_empty());
        let line = typed("abc", &[(Key::Left, SHIFT), (Key::Left, FREE), (Key::Backspace, FREE)]);
        assert_eq!(line.text(), "ac");
    }

    #[test]
    fn several_lines_become_one() {
        assert_eq!(typed("one\r\ntwo\nthree\n", &[]).text(), "one two three");
    }

    #[test]
    fn an_input_method_writes_before_it_is_done() {
        let mut line = Line::new("ab");
        line.press(Key::Left, FREE);
        line.compose("にほ");
        assert_eq!((line.text(), line.sight().text.as_str()), ("ab", "aにほb"));
        assert_eq!(line.press(Key::Backspace, FREE), None);
        line.compose("");
        line.write("日本");
        assert_eq!(line.text(), "a日本b");
    }

    #[test]
    fn the_cursor_is_always_seen_and_found_with_the_pointer() {
        let font = Font::medium(16.0);
        let mut line = Line::new("What is the weather like in Lisbon tomorrow afternoon");
        assert!(line.sight().cursor(200.0, font) <= 200.0);
        line.point(-5.0, 200.0, font, false);
        assert!(line.sight().cursor(200.0, font) >= 0.0);
        line.press(Key::Home, FREE);
        line.point(1000.0, 200.0, font, true);
        assert_eq!(line.press(Key::Copy, FREE), Some(Clip::Copy(line.text().into())));
        line.point(12.0, 200.0, font, false);
        line.select_word();
    }
}

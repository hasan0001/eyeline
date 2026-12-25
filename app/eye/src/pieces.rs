//! What hangs from the orb: the pill, captions, the field and the cards. Each is a value that says all about how it looks, so
//! that it is drawn again only when it has changed.

use crate::canvas::{Canvas, round};
use crate::captions::{self, Caption};
use crate::line::LineSight;
use crate::look::{CARD, FIELD, Look, MARGIN, MOST_PILL, PILL, Taste, fade};
use crate::place::Rect;
use crate::state::Status;
use crate::text::{Font, Laid, lay, lay_centred, lay_end, lay_start};
use tiny_skia::Color;

/// Something that can be pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Spot {
    /// Ends what the AI does.
    Stop,
    /// The pill that counts the tasks.
    Tasks,
    /// The button of a card.
    Weak,
    Strong,
    /// Words that can be scrolled.
    Words,
    /// A line for typing.
    Line,
    /// One of a list: an entry of a menu, an AI or a model.
    One(usize),
    /// Where one gets the AI of that number.
    Get(usize),
    /// Opens the list of the cameras.
    Cameras,
    Back,
    Go,
}

/// What the pointer does to a piece.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Touch {
    pub over: Option<Spot>,
    pub pressed: bool,
}

impl Touch {
    /// How much stronger or weaker the ground of a button is because of it.
    pub fn on(&self, spot: Spot) -> f32 {
        match self.over == Some(spot) {
            true if self.pressed => 0.2,
            true => 0.1,
            false => 0.0,
        }
    }
}

/// A canvas for something of this size and its shadow, with the ground that it stands on.
pub fn ground((width, height): (f64, f64), radius: f64, look: Look, cover: f32, dots: f64) -> Canvas {
    let mut canvas = Canvas::new((width + 2.0 * MARGIN, height + 2.0 * MARGIN), dots);
    let rect = Rect::new(MARGIN, MARGIN, width, height);
    let shape = round(rect, radius);
    canvas.shadow(&shape, 5.0, 2.0, 0.22);
    // What is behind it shines through, and not its shadow.
    canvas.cut(&shape);
    canvas.fill(&shape, fade(look.surface, cover));
    canvas.edge(rect, radius, look.edge);
    canvas
}

/// A button as wide as `rect`, with round ends. A main one that cannot be pressed has no ground, so that its name can be read.
pub fn button(canvas: &mut Canvas, rect: Rect, name: &str, strong: bool, look: Look, touched: f32, enabled: bool) {
    let name = lay(name, Font::strong(if rect.height > 40.0 { 16.0 } else { 13.0 }), None);
    if strong && !enabled {
        canvas.edge(rect, rect.height / 2.0, look.edge);
        return canvas.label(&name, rect, look.quiet);
    }
    let part = if enabled { 1.0 } else { 0.4 };
    let (ink, under) = if strong { (look.on_accent, look.accent) } else { (look.ink, look.ink) };
    let rest = if strong { 1.0 - touched } else { 0.1 + touched };
    canvas.round(rect, rect.height / 2.0, fade(under, rest * part));
    canvas.label(&name, rect, fade(ink, part));
}

/// A word or two about what goes on, and the button that ends it.
#[derive(Clone, Debug, PartialEq)]
pub struct Pill {
    pub status: Status,
    pub touch: Touch,
    pub taste: Taste,
}

const PILL_FONT: Font = Font::medium(12.5);
const STOP: f64 = 18.0;

impl Pill {
    fn words(&self) -> Laid {
        lay_start(&self.status.text, PILL_FONT, MOST_PILL - 11.0 - self.behind())
    }

    /// The room behind the words.
    fn behind(&self) -> f64 {
        if self.status.stops { 6.0 + STOP + 4.0 } else { 11.0 }
    }

    pub fn size(&self) -> (f64, f64) {
        ((11.0 + self.words().width + self.behind()).ceil(), PILL)
    }

    fn stop(&self) -> Rect {
        Rect::new(self.size().0 - 4.0 - STOP, (PILL - STOP) / 2.0, STOP, STOP)
    }

    pub fn spots(&self) -> Vec<(Rect, Spot)> {
        if self.status.lists {
            return vec![(Rect::new(0.0, 0.0, self.size().0, PILL), Spot::Tasks)];
        }
        // A little larger than it looks, up to the end of the pill.
        let stop = self.stop();
        if self.status.stops { vec![(Rect::new(stop.x - 4.0, 0.0, STOP + 8.0, PILL), Spot::Stop)] } else { Vec::new() }
    }

    pub fn draw(&self, dots: f64) -> Canvas {
        let look = Look::new(self.taste);
        let mut canvas = ground(self.size(), PILL / 2.0, look, look.cover, dots);
        let touched = self.touch.on(Spot::Tasks);
        if touched > 0.0 {
            canvas.round(Rect::new(MARGIN, MARGIN, self.size().0, PILL), PILL / 2.0, fade(look.ink, touched));
        }
        let words = self.words();
        canvas.words(&words, (MARGIN + 11.0, MARGIN + (PILL - words.height) / 2.0), look.ink);
        if self.status.stops {
            let stop = self.stop().moved(MARGIN, MARGIN);
            canvas.circle(stop.middle(), STOP / 2.0, fade(look.ink, 0.9 - self.touch.on(Spot::Stop)));
            canvas.round(stop.grown(-5.5), 1.5, look.surface);
        }
        canvas
    }
}

/// What somebody says.
#[derive(Clone, Debug, PartialEq)]
pub struct Bubble {
    pub caption: Caption,
    pub taste: Taste,
}

impl Bubble {
    fn width(&self) -> f64 {
        captions::width(&self.caption)
    }

    fn words(&self) -> Laid {
        if self.caption.is_person {
            lay_end(&self.caption.text, captions::FONT, self.width())
        } else {
            lay_centred(&self.caption.text, captions::FONT, self.width())
        }
    }

    pub fn size(&self) -> (f64, f64) {
        (self.width() + 32.0, self.words().height + 16.0)
    }

    pub fn draw(&self, dots: f64) -> Canvas {
        let look = Look::bubble(self.taste);
        let cover = if look.cover == 1.0 { 1.0 } else { 0.98 };
        let mut canvas = ground(self.size(), 18.0, look, cover, dots);
        let ink = if self.caption.is_person { look.quiet } else { look.ink };
        canvas.words(&self.words(), (MARGIN + 16.0, MARGIN + 8.0), ink);
        canvas
    }
}

/// Typing instead of speaking.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub line: LineSight,
    pub has_keys: bool,
    pub taste: Taste,
}

impl Field {
    pub const SIZE: (f64, f64) = (FIELD, 36.0);
    pub const FONT: Font = captions::FONT;
    /// Where its words are.
    pub const WORDS: Rect = Rect::new(14.0, 0.0, FIELD - 28.0, 36.0);

    pub fn draw(&self, dots: f64) -> Canvas {
        let look = Look::bubble(self.taste);
        let mut canvas = ground(Field::SIZE, 18.0, look, 1.0, dots);
        let words = Field::WORDS.moved(MARGIN, MARGIN);
        self.line.draw(&mut canvas, words, Field::FONT, look, "Type a message", self.has_keys);
        canvas
    }
}

/// What needs the person: a question, a problem, or something to read.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub text: String,
    /// Instead of words: things that go on, each with a button that ends it.
    pub list: Vec<String>,
    /// The words are a question.
    pub is_strong: bool,
    /// The most height that the words get. Above it they scroll.
    pub most: f64,
    /// How far they have been scrolled.
    pub scrolled: f64,
    pub weak: Option<String>,
    pub strong: Option<String>,
    /// The buttons have long names and stand below each other, the strong one first.
    pub is_stacked: bool,
    /// Too new to be pressed: a click now was meant for what was there before.
    pub is_new: bool,
    pub touch: Touch,
    pub taste: Taste,
}

const PADDING: f64 = 16.0;
const BUTTON: f64 = 32.0;
const NOTE: Font = Font::medium(12.0);
/// A line of the list, and its button.
const LINE: f64 = 34.0;
const END: (f64, f64) = (56.0, 26.0);

impl Card {
    fn font(&self) -> Font {
        if self.is_strong { Font::medium(14.0) } else { Font::regular(14.0) }
    }

    fn words(&self) -> Laid {
        lay(&self.text, self.font(), Some(CARD - 2.0 * PADDING))
    }

    /// The part of the words that is seen, how far they can be scrolled, and whether that needs a note.
    fn seen(&self, words: &Laid) -> (Rect, f64) {
        let height = words.height.min(self.most);
        (Rect::new(PADDING, PADDING, CARD - 2.0 * PADDING, height), words.height - height)
    }

    /// How far it can be scrolled.
    pub fn room(&self) -> f64 {
        self.seen(&self.words()).1
    }

    /// Where the buttons begin.
    fn below(&self) -> f64 {
        if !self.list.is_empty() {
            return PADDING + self.list.len() as f64 * LINE - (LINE - END.1) + 12.0;
        }
        let (seen, room) = self.seen(&self.words());
        seen.bottom() + if room > 0.0 { 6.0 + NOTE.line() } else { 0.0 } + 12.0
    }

    pub fn size(&self) -> (f64, f64) {
        let bottom = self.buttons().iter().map(|(rect, _)| rect.bottom()).fold(self.below() + BUTTON, f64::max);
        (CARD, bottom + PADDING)
    }

    fn buttons(&self) -> Vec<(Rect, Spot)> {
        let names = [(&self.weak, Spot::Weak), (&self.strong, Spot::Strong)];
        let names: Vec<Spot> = names.iter().filter(|(name, _)| name.is_some()).map(|(_, spot)| *spot).collect();
        let room = CARD - 2.0 * PADDING;
        if self.is_stacked {
            let y = |at| self.below() + at as f64 * (BUTTON + 8.0);
            let place = |(at, spot)| (Rect::new(PADDING, y(at), room, BUTTON), spot);
            return names.into_iter().rev().enumerate().map(place).collect();
        }
        let width = (room - 8.0 * (names.len().max(1) - 1) as f64) / names.len().max(1) as f64;
        let y = self.below();
        let place = |(at, spot)| (Rect::new(PADDING + at as f64 * (width + 8.0), y, width, BUTTON), spot);
        names.into_iter().enumerate().map(place).collect()
    }

    /// The buttons beside the list.
    fn ends(&self) -> impl Iterator<Item = Rect> {
        let place = |at| Rect::new(CARD - PADDING - END.0, PADDING + at as f64 * LINE, END.0, END.1);
        (0..self.list.len()).map(place)
    }

    pub fn spots(&self) -> Vec<(Rect, Spot)> {
        let mut spots = if self.is_new { Vec::new() } else { self.buttons() };
        if !self.is_new {
            spots.extend(self.ends().enumerate().map(|(at, rect)| (rect, Spot::One(at))));
        }
        spots.push((Rect::new(0.0, 0.0, CARD, self.below()), Spot::Words));
        spots
    }

    pub fn draw(&self, dots: f64) -> Canvas {
        let look = Look::new(self.taste);
        let mut canvas = ground(self.size(), 20.0, look, 1.0, dots);
        let words = self.words();
        let (seen, room) = self.seen(&words);
        if room > 0.0 {
            let scrolled = self.scrolled.clamp(0.0, room);
            canvas.inside(seen.moved(MARGIN, MARGIN), |part| part.words(&words, (0.0, -scrolled), look.ink));
            let note = match ((room - scrolled) / self.font().line()).round() as usize {
                0 => "This is the end.".to_string(),
                1 => "1 more line below".to_string(),
                lines => format!("{lines} more lines below"),
            };
            canvas.words(&lay(&note, NOTE, None), (MARGIN + PADDING, MARGIN + seen.bottom() + 6.0), look.quiet);
        } else {
            canvas.words(&words, (MARGIN + PADDING, MARGIN + PADDING), look.ink);
        }
        for (at, (name, end)) in self.list.iter().zip(self.ends()).enumerate() {
            let words = lay_start(name, self.font(), CARD - 2.0 * PADDING - END.0 - 10.0);
            let y = end.middle().1 - words.height / 2.0;
            canvas.words(&words, (MARGIN + PADDING, MARGIN + y), look.ink);
            let touched = self.touch.on(Spot::One(at));
            button(&mut canvas, end.moved(MARGIN, MARGIN), "Stop", false, look, touched, !self.is_new);
        }
        for (rect, spot) in self.buttons() {
            let name = match spot {
                Spot::Weak => &self.weak,
                Spot::Strong => &self.strong,
                _ => &None,
            };
            let Some(name) = name else { continue };
            let rect = rect.moved(MARGIN, MARGIN);
            button(&mut canvas, rect, name, spot == Spot::Strong, look, self.touch.on(spot), !self.is_new);
        }
        canvas
    }
}

/// A tick, as beside something that is on.
pub fn tick(canvas: &mut Canvas, (x, y): (f64, f64), colour: Color) {
    let (x, y) = (x as f32, y as f32);
    let tick = crate::canvas::path(|path| {
        path.move_to(x - 4.0, y + 0.3);
        path.line_to(x - 1.3, y + 3.0);
        path.line_to(x + 4.0, y - 3.4);
    });
    canvas.line(&tick, 1.7, colour);
}

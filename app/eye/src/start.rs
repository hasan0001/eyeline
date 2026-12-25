//! The window of the first start: which AI Eyeline should use, which of its models, and whether it may click and type.
//! "More..." in the menu opens it too.

use crate::canvas::Canvas;
use crate::hand::{self, Doing, DropLook};
use crate::line::{Clip, Held, Key, Line};
use crate::look::{Look, Taste, fade};
use crate::menu::{OWN, arrow, model};
use crate::orb;
use crate::pieces::{Spot, Touch, button};
use crate::place::Rect;
use crate::state::{Face, Orb};
use crate::text::{Font, lay, lay_centred, lay_start};
use parts::{Choices, Provider};

pub const TITLE: &str = "Eyeline";
const WIDTH: f64 = 560.0;
const SIDE: f64 = 32.0;
const INNER: f64 = WIDTH - 2.0 * SIDE;
/// Two things beside each other.
const HALF: f64 = (INNER - 12.0) / 2.0;
const HEAD: f64 = 108.0;
const LARGE: f64 = 60.0;
const SMALL: f64 = 46.0;
const LINE: f64 = 36.0;
const MODEL: f64 = 38.0;
/// So many models are seen at once.
const MODELS: usize = 8;

const SECTION: Font = Font::strong(12.5);
const NAME: Font = Font::medium(13.5);
const NOTE: Font = Font::regular(12.0);
/// The font of the line for another program.
pub const FONT: Font = Font::regular(13.5);

const CLICK: &str =
    "Where it clicks, you see this pointer.\nYou can switch it off at any time: right click on the eye.";

/// What the window asks.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Page {
    Which,
    /// Which model of this AI.
    Model(usize),
    /// Whether Eyeline may click and type.
    Click,
}

/// All that the window shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Start {
    providers: Vec<Provider>,
    page: Page,
    model: usize,
    scrolled: f64,
    pub line: Line,
    pub touch: Touch,
    /// The keys go to this window.
    pub has_keys: bool,
    pub taste: Taste,
    /// The question whether it may click has only just come. A click now was meant for what was there before.
    pub is_new: bool,
}

/// What the person has decided.
#[derive(Clone, Debug, PartialEq)]
pub enum Decided {
    Use {
        provider: String,
        model: String,
    },
    /// Show this page in the browser.
    Visit(String),
    MayClick(bool),
}

struct Part {
    rect: Rect,
    kind: Kind,
}

enum Kind {
    Head(&'static str),
    /// An AI on this computer.
    There(usize),
    /// One that is not, with the button that shows where to get it.
    Missing(usize),
    Line,
    UseLine,
    Models,
    Login,
    Back,
    Go,
    Click,
    No,
    Yes,
}

impl Start {
    pub fn new(providers: Vec<Provider>, taste: Taste) -> Start {
        let (line, touch) = (Line::default(), Touch::default());
        Start {
            providers,
            page: Page::Which,
            model: 0,
            scrolled: 0.0,
            line,
            touch,
            has_keys: false,
            taste,
            is_new: false,
        }
    }

    /// The same window with the question whether Eyeline may click and type.
    pub fn ask_click(&mut self) {
        (self.page, self.touch) = (Page::Click, Touch::default());
    }

    pub fn asks_click(&self) -> bool {
        self.page == Page::Click
    }

    /// The AI whose models are shown.
    fn chosen(&self) -> Option<&Provider> {
        match self.page {
            Page::Model(index) => self.providers.get(index),
            Page::Which | Page::Click => None,
        }
    }

    /// The list has changed: an AI may have come onto this computer.
    pub fn know(&mut self, providers: Vec<Provider>) {
        if let Some(id) = self.chosen().map(|provider| &provider.id) {
            self.page = providers.iter().position(|provider| provider.id == *id).map_or(Page::Which, Page::Model);
        }
        self.providers = providers;
    }

    fn is_there(&self) -> bool {
        self.providers.iter().any(|provider| provider.installed)
    }

    fn parts(&self) -> Vec<Part> {
        let mut parts = Vec::new();
        let mut y = HEAD;
        let mut add = |rect, kind| parts.push(Part { rect, kind });
        let column = |at: usize| SIDE + (at % 2) as f64 * (HALF + 12.0);
        let bottom = || self.size().1 - 28.0 - 32.0;
        if self.page == Page::Click {
            let bottom = bottom();
            add(Rect::new(SIDE, y, INNER, bottom - 24.0 - y), Kind::Click);
            add(Rect::new(WIDTH - SIDE - 240.0, bottom, 110.0, 32.0), Kind::No);
            add(Rect::new(WIDTH - SIDE - 120.0, bottom, 120.0, 32.0), Kind::Yes);
            return parts;
        }
        if let Some(provider) = self.chosen() {
            let height = provider.models.len().min(MODELS) as f64 * MODEL;
            add(Rect::new(SIDE, y, INNER, height), Kind::Models);
            let bottom = bottom();
            add(Rect::new(SIDE, bottom - 14.0 - 2.0 * NOTE.line(), INNER, 2.0 * NOTE.line()), Kind::Login);
            add(Rect::new(WIDTH - SIDE - 240.0, bottom, 110.0, 32.0), Kind::Back);
            add(Rect::new(WIDTH - SIDE - 120.0, bottom, 120.0, 32.0), Kind::Go);
            return parts;
        }
        let (there, missing): (Vec<usize>, Vec<usize>) =
            (0..self.providers.len()).partition(|&index| self.providers[index].installed);
        if !there.is_empty() {
            add(Rect::new(SIDE, y, INNER, 16.0), Kind::Head("On this computer"));
            y += 24.0;
            for (at, &index) in there.iter().enumerate() {
                let rect = Rect::new(column(at), y + (at / 2) as f64 * (LARGE + 10.0), HALF, LARGE);
                add(rect, Kind::There(index));
            }
            y += there.len().div_ceil(2) as f64 * (LARGE + 10.0) + 14.0;
        }
        if !missing.is_empty() {
            let head =
                if there.is_empty() { "Get one of these, then come back here" } else { "Others that you can get" };
            add(Rect::new(SIDE, y, INNER, 16.0), Kind::Head(head));
            y += 22.0;
            for (at, &index) in missing.iter().enumerate() {
                let rect = Rect::new(column(at), y + (at / 2) as f64 * SMALL, HALF, SMALL);
                add(rect, Kind::Missing(index));
            }
            y += missing.len().div_ceil(2) as f64 * SMALL + 16.0;
        }
        add(Rect::new(SIDE, y, INNER, 16.0), Kind::Head("Another program"));
        y += 24.0;
        add(Rect::new(SIDE, y, INNER - 90.0, LINE), Kind::Line);
        add(Rect::new(WIDTH - SIDE - 78.0, y + 2.0, 78.0, 32.0), Kind::UseLine);
        parts
    }

    /// All pages have the size of the first one, so that nothing jumps.
    pub fn size(&self) -> (f64, f64) {
        let first = Start { page: Page::Which, ..self.clone() };
        let most = first.parts().iter().map(|part| part.rect.bottom()).fold(0.0, f64::max);
        (WIDTH, (most + 28.0).max(440.0))
    }

    pub fn spots(&self) -> Vec<(Rect, Spot)> {
        let mut spots = Vec::new();
        for Part { rect, kind } in self.parts() {
            match kind {
                Kind::There(index) => spots.push((rect, Spot::One(index))),
                Kind::Missing(index) => spots.push((get(rect), Spot::Get(index))),
                Kind::Line => spots.push((rect, Spot::Line)),
                Kind::UseLine if !self.line.is_empty() => spots.push((rect, Spot::Strong)),
                Kind::Back => spots.push((rect, Spot::Back)),
                Kind::Go => spots.push((rect, Spot::Go)),
                Kind::Models => {
                    let rows = self.model_rows(rect).into_iter();
                    spots.extend(rows.map(|(index, row)| (row, Spot::One(index))));
                }
                Kind::No if !self.is_new => spots.push((rect, Spot::Weak)),
                Kind::Yes if !self.is_new => spots.push((rect, Spot::Strong)),
                Kind::Head(_) | Kind::UseLine | Kind::Login | Kind::Click | Kind::No | Kind::Yes => {}
            }
        }
        spots
    }

    fn model_rows(&self, list: Rect) -> Vec<(usize, Rect)> {
        let count = self.chosen().map_or(0, |one| one.models.len());
        let row = |index: usize| Rect::new(list.x, list.y + index as f64 * MODEL - self.scrolled, list.width, MODEL);
        let rows = (0..count).map(|index| (index, row(index)));
        rows.filter(|(_, row)| row.middle().1 > list.y && row.middle().1 < list.bottom()).collect()
    }

    /// The wheel has been turned by so many points.
    pub fn scroll(&mut self, by: f64) {
        let count = self.chosen().map_or(0, |one| one.models.len());
        let room = (count as f64 - MODELS as f64).max(0.0) * MODEL;
        self.scrolled = (self.scrolled + by).clamp(0.0, room);
    }

    pub fn press(&mut self, spot: Spot, choices: &Choices) -> Option<Decided> {
        if self.page == Page::Click {
            return match spot {
                Spot::Strong => Some(Decided::MayClick(true)),
                Spot::Weak => Some(Decided::MayClick(false)),
                _ => None,
            };
        }
        match (self.chosen(), spot) {
            (Some(provider), Spot::One(index)) if index < provider.models.len() => self.model = index,
            (Some(provider), Spot::Go) => {
                let model = provider.models.get(self.model).map_or(String::new(), |model| model.id.clone());
                return Some(Decided::Use { provider: provider.id.clone(), model });
            }
            (Some(_), Spot::Back) => (self.page, self.scrolled) = (Page::Which, 0.0),
            (None, Spot::One(index)) => {
                let provider = self.providers.get(index)?;
                // With nothing to choose from, there is nothing to ask.
                if provider.models.len() < 2 {
                    let model = provider.models.first().map_or(String::new(), |model| model.id.clone());
                    return Some(Decided::Use { provider: provider.id.clone(), model });
                }
                let model = model(provider, choices);
                self.model = provider.models.iter().position(|one| one.id == model).unwrap_or(0);
                (self.page, self.scrolled) = (Page::Model(index), 0.0);
                self.reveal();
            }
            (None, Spot::Get(index)) => return Some(Decided::Visit(self.providers.get(index)?.site.clone())),
            (None, Spot::Strong) => {
                let line = self.line.text().trim();
                return (!line.is_empty())
                    .then(|| Decided::Use { provider: format!("{OWN}{line}"), model: String::new() });
            }
            _ => {}
        }
        self.touch = Touch::default();
        None
    }

    fn reveal(&mut self) {
        let top = self.model as f64 * MODEL;
        self.scrolled = self.scrolled.min(top).max(top + MODEL - MODELS as f64 * MODEL);
        self.scroll(0.0);
    }

    /// Returns what the person has decided, and what the clipboard has to do.
    pub fn key(&mut self, key: Key, held: Held, choices: &Choices) -> (Option<Decided>, Option<Clip>) {
        if self.page == Page::Click {
            // A no may come from the keyboard, a yes only from the person's hand on the mouse: whatever types may be a
            // program.
            return ((key == Key::Escape).then_some(Decided::MayClick(false)), None);
        }
        if self.chosen().is_some() {
            let count = self.chosen().map_or(0, |one| one.models.len());
            match key {
                Key::Enter => return (self.press(Spot::Go, choices), None),
                Key::Escape => return (self.press(Spot::Back, choices), None),
                Key::Down => self.model = (self.model + 1).min(count.saturating_sub(1)),
                Key::Up => self.model = self.model.saturating_sub(1),
                _ => return (None, None),
            }
            self.reveal();
            return (None, None);
        }
        match key {
            Key::Enter if !self.line.is_empty() => (self.press(Spot::Strong, choices), None),
            Key::Enter => match self.touch.over {
                Some(spot @ (Spot::One(_) | Spot::Get(_))) => (self.press(spot, choices), None),
                _ => (None, None),
            },
            // From one button to the next.
            Key::Tab | Key::Down | Key::Up => {
                let spots: Vec<Spot> = self.spots().into_iter().map(|(_, spot)| spot).collect();
                let buttons: Vec<Spot> = spots.into_iter().filter(|spot| *spot != Spot::Line).collect();
                let at = buttons.iter().position(|spot| Some(*spot) == self.touch.over);
                let count = buttons.len().max(1);
                let next = match (at, key == Key::Up || held.shift) {
                    (None, false) => 0,
                    (None, true) => count - 1,
                    (Some(at), back) => (at + if back { count - 1 } else { 1 }) % count,
                };
                self.touch = Touch { over: buttons.get(next).copied(), pressed: false };
                (None, None)
            }
            _ => (None, self.line.press(key, held)),
        }
    }

    /// Where the words of the line are.
    pub fn words(&self) -> Option<Rect> {
        let line = self.parts().into_iter().find(|part| matches!(part.kind, Kind::Line))?.rect;
        Some(Rect::new(line.x + 12.0, line.y, line.width - 24.0, line.height))
    }

    pub fn draw(&self, dots: f64) -> Canvas {
        let look = Look::new(self.taste);
        let size = self.size();
        let mut canvas = Canvas::new(size, dots);
        canvas.round(Rect::new(0.0, 0.0, size.0, size.1), 0.0, look.surface);
        let eye = orb::Sight::still(Orb { face: Face::Open, is_lit: true, is_alone: false }, 0.6);
        canvas.put(&orb::draw(&eye, dots), (SIDE - 8.0, 22.0));
        let (title, note) = match self.chosen() {
            _ if self.page == Page::Click => (
                "May Eyeline click and type?".into(),
                "It does so for you when you tell it to, and never types passwords.",
            ),
            Some(provider) => (
                format!("Which model of {}?", provider.name),
                "You can change it whenever you like: right click on the eye.",
            ),
            None if self.is_there() => (
                "Which AI should Eyeline use?".into(),
                "It works with the program and the login that you already have.",
            ),
            None => ("Which AI should Eyeline use?".into(), "There is no AI program on this computer yet."),
        };
        let words = SIDE + 62.0;
        canvas.words(&lay_start(&title, Font::strong(21.0), WIDTH - words - SIDE), (words, 27.0), look.ink);
        canvas.words(&lay_start(note, FONT, WIDTH - words - SIDE), (words, 56.0), look.quiet);
        for Part { rect, kind } in self.parts() {
            self.draw_part(&mut canvas, rect, kind, look);
        }
        canvas
    }

    fn draw_part(&self, canvas: &mut Canvas, rect: Rect, kind: Kind, look: Look) {
        let is_over = |spot| self.touch.over == Some(spot);
        let touched = |spot| match is_over(spot) {
            true if self.touch.pressed => 0.2,
            true => 0.1,
            false => 0.0,
        };
        let middle = rect.middle().1;
        match kind {
            Kind::Head(name) => canvas.words(&lay_start(name, SECTION, rect.width), (rect.x, rect.y), look.quiet),
            Kind::There(index) => {
                let (provider, spot) = (&self.providers[index], Spot::One(index));
                canvas.round(rect, 14.0, fade(look.ink, 0.055 + touched(spot) / 2.0));
                canvas.edge(rect, 14.0, if is_over(spot) { look.accent } else { look.edge });
                let name = lay_start(&provider.name, Font::strong(16.0), rect.width - 54.0);
                canvas.words(&name, (rect.x + 20.0, middle - name.height / 2.0), look.ink);
                arrow(canvas, (rect.right() - 20.0, middle), (1.0, 0.0), look.quiet);
            }
            Kind::Missing(index) => {
                let provider = &self.providers[index];
                let room = rect.width - 84.0;
                canvas.words(&lay_start(&provider.name, NAME, room), (rect.x, middle - 16.0), look.ink);
                canvas.words(&lay_start(&place(&provider.site), NOTE, room), (rect.x, middle + 1.0), look.quiet);
                let spot = Spot::Get(index);
                button(canvas, get(rect), "Get it", false, look, touched(spot), true);
            }
            Kind::Line => {
                canvas.round(rect, 10.0, fade(look.ink, 0.055));
                canvas.edge(rect, 10.0, if self.has_keys && !self.line.is_empty() { look.accent } else { look.edge });
                let words = Rect::new(rect.x + 12.0, rect.y, rect.width - 24.0, rect.height);
                self.line.sight().draw(
                    canvas,
                    words,
                    FONT,
                    look,
                    "Its command, for example my-agent --acp",
                    self.has_keys,
                );
            }
            Kind::UseLine => button(canvas, rect, "Use", true, look, touched(Spot::Strong), !self.line.is_empty()),
            Kind::Models => self.draw_models(canvas, rect, look),
            Kind::Login => {
                let Some(provider) = self.chosen() else { return };
                if !provider.login.is_empty() {
                    let text = format!("Not logged in to {} yet? {}", provider.name, provider.login);
                    canvas.words(&lay(&text, NOTE, Some(rect.width)), (rect.x, rect.y), look.quiet);
                }
            }
            Kind::Back => button(canvas, rect, "Back", false, look, touched(Spot::Back), true),
            Kind::Go => button(canvas, rect, "Use", true, look, touched(Spot::Go), true),
            Kind::Click => {
                // Eyeline's own pointer, so that one knows it when it comes.
                let drop = hand::draw(DropLook { doing: Doing::Click, ring: Some(0.25) }, canvas.dots() * 2.0);
                let (x, middle) = rect.middle();
                canvas.put(&drop, (x - hand::SIDE - 14.0, middle - 44.0 - hand::SIDE));
                let words = lay_centred(CLICK, NAME, rect.width);
                canvas.words(&words, (rect.x, rect.bottom() - words.height - 8.0), look.quiet);
            }
            Kind::No => button(canvas, rect, "Not now", false, look, touched(Spot::Weak), !self.is_new),
            Kind::Yes => button(canvas, rect, "Yes", true, look, touched(Spot::Strong), !self.is_new),
        }
    }

    fn draw_models(&self, canvas: &mut Canvas, list: Rect, look: Look) {
        let Some(provider) = self.chosen() else { return };
        canvas.inside(list, |part| {
            for (index, model) in provider.models.iter().enumerate() {
                let rect = Rect::new(0.0, index as f64 * MODEL - self.scrolled, list.width, MODEL);
                if rect.bottom() < 0.0 || rect.y > list.height {
                    continue;
                }
                let is_chosen = index == self.model;
                let over = if self.touch.over == Some(Spot::One(index)) { 0.05 } else { 0.0 };
                let cover = if is_chosen { 0.08 } else { 0.0 } + over;
                part.round(Rect::new(0.0, rect.y + 1.0, rect.width, MODEL - 2.0), 10.0, fade(look.ink, cover));
                let middle = (20.0, rect.middle().1);
                if is_chosen {
                    part.circle(middle, 8.0, look.accent);
                    part.circle(middle, 3.0, look.on_accent);
                } else {
                    part.line(&crate::canvas::circle(middle, 7.5), 1.0, fade(look.ink, 0.45));
                }
                let name = lay_start(&model.name, NAME, rect.width - 150.0);
                part.words(&name, (40.0, middle.1 - name.height / 2.0), look.ink);
                if index == 0 {
                    let first = lay("A good start", NOTE, None);
                    part.words(&first, (rect.width - 14.0 - first.width, middle.1 - first.height / 2.0), look.quiet);
                }
            }
        });
        if provider.models.len() > MODELS {
            let whole = provider.models.len() as f64 * MODEL;
            let (part, gone) = (list.height / whole, self.scrolled / whole);
            let bar = Rect::new(list.right() + 6.0, list.y + gone * list.height, 4.0, part * list.height);
            canvas.round(bar, 2.0, fade(look.ink, 0.3));
        }
    }
}

/// The button "Get it" in the row of an AI.
fn get(row: Rect) -> Rect {
    Rect::new(row.right() - 68.0, row.middle().1 - 14.0, 68.0, 28.0)
}

/// "claude.com" of a whole address.
fn place(site: &str) -> String {
    let site = site.split_once("://").map_or(site, |(_, rest)| rest);
    site.split('/').next().unwrap_or(site).trim_start_matches("www.").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::{sample, usual};

    fn start(providers: Vec<Provider>) -> Start {
        Start::new(providers, Taste::default())
    }

    /// Clicks in the middle of what is there.
    fn click(start: &mut Start, spot: Spot) -> Option<Decided> {
        let spots = start.spots();
        let (rect, _) = spots.iter().find(|(_, one)| *one == spot).expect("it is there");
        let first = spots.iter().find(|(other, _)| other.holds(rect.middle())).map(|(_, one)| *one);
        assert_eq!(first, Some(spot), "something else lies there");
        start.press(spot, &Choices::default())
    }

    #[test]
    fn two_clicks_are_enough() {
        let mut start = start(sample());
        assert_eq!(click(&mut start, Spot::One(0)), None);
        let decided = Decided::Use { provider: "claude".into(), model: "claude-sonnet-5-6".into() };
        assert_eq!(click(&mut start, Spot::Go), Some(decided));
    }

    #[test]
    fn one_can_go_back_and_choose_another_model() {
        let mut start = start(sample());
        click(&mut start, Spot::One(0));
        click(&mut start, Spot::Back);
        click(&mut start, Spot::One(1));
        click(&mut start, Spot::One(2));
        let decided = Decided::Use { provider: "codex".into(), model: "gpt-6-luna".into() };
        assert_eq!(click(&mut start, Spot::Go), Some(decided));
    }

    #[test]
    fn without_models_nothing_is_asked() {
        let mut providers = usual();
        providers[2].installed = true;
        let mut start = start(providers);
        let decided = Decided::Use { provider: "opencode".into(), model: String::new() };
        assert_eq!(click(&mut start, Spot::One(2)), Some(decided));
    }

    #[test]
    fn others_are_a_click_away() {
        let mut start = start(sample());
        assert_eq!(click(&mut start, Spot::Get(2)), Some(Decided::Visit("https://opencode.ai".into())));
        // It has been installed meanwhile.
        let mut providers = sample();
        providers[2].installed = true;
        start.know(providers);
        assert!(start.spots().iter().any(|(_, spot)| *spot == Spot::One(2)));
    }

    #[test]
    fn only_a_hand_can_say_yes_and_not_at_once() {
        let mut start = start(sample());
        let size = start.size();
        start.ask_click();
        start.is_new = true;
        assert_eq!((start.spots(), start.size()), (vec![], size));
        start.is_new = false;
        assert_eq!(click(&mut start, Spot::Strong), Some(Decided::MayClick(true)));
        assert_eq!(click(&mut start, Spot::Weak), Some(Decided::MayClick(false)));
        let mut press = |key| start.key(key, Held::default(), &Choices::default()).0;
        assert_eq!([Key::Enter, Key::Tab, Key::Enter].map(&mut press), [None, None, None]);
        assert_eq!(press(Key::Escape), Some(Decided::MayClick(false)));
    }

    #[test]
    fn a_program_of_ones_own_can_be_named() {
        let mut start = start(usual());
        assert!(!start.spots().iter().any(|(_, spot)| *spot == Spot::Strong));
        start.line.write(" /opt/my-agent --acp ");
        let decided = Decided::Use { provider: "program:/opt/my-agent --acp".into(), model: String::new() };
        assert_eq!(start.key(Key::Enter, Held::default(), &Choices::default()).0, Some(decided));
    }

    #[test]
    fn the_keys_are_enough() {
        let (mut start, choices) = (start(sample()), Choices::default());
        for key in [Key::Tab, Key::Down, Key::Enter, Key::Down, Key::Down, Key::Down, Key::Up] {
            assert_eq!(start.key(key, Held::default(), &choices), (None, None));
        }
        let decided = Decided::Use { provider: "codex".into(), model: "gpt-6.3-astra".into() };
        assert_eq!(start.key(Key::Enter, Held::default(), &choices).0, Some(decided));
    }

    #[test]
    fn hundreds_of_models_can_be_scrolled() {
        let mut providers = sample();
        providers[0].models =
            (0..300).map(|n| parts::Model { id: format!("m{n}"), name: format!("Model {n}") }).collect();
        let mut choices = Choices::default();
        choices.models.insert("claude".into(), "m200".into());
        let mut start = start(providers);
        start.press(Spot::One(0), &choices);
        // The one that was chosen last is seen.
        assert!(start.spots().iter().any(|(_, spot)| *spot == Spot::One(200)));
        start.scroll(1e9);
        assert!(start.spots().iter().any(|(_, spot)| *spot == Spot::One(299)));
        assert!(start.spots().len() < 14);
    }
}

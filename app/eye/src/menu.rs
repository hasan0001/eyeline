//! The menu of the eye. It is drawn here and not by the system, so that it is the same everywhere, needs no other library on
//! Linux, and never takes the keyboard from the app in front.

use crate::canvas::{Canvas, path};
use crate::look::{Look, MARGIN, Taste, fade};
use crate::pieces::{Spot, ground, tick};
use crate::place::Rect;
use crate::state::State;
use crate::text::{Font, lay, lay_start};
use parts::{Choices, Provider, Saving};

pub const VOICES: [&str; 10] =
    ["miles", "easton", "trevor", "micah", "russell", "harper", "hadley", "marlowe", "zoey", "everly"];

/// What an entry does.
#[derive(Clone, Debug, PartialEq)]
pub enum Pick {
    Microphone,
    /// Only what is said to its name counts.
    Aside,
    /// Only the voice that the ears know counts.
    MyVoice,
    Type,
    LastAnswer,
    Tasks,
    /// The AI of this id.
    Provider(String),
    /// The window in which one chooses an AI.
    More,
    /// The model of this id, of the AI that is in use.
    Model(String),
    Voice(String),
    Captions,
    MayClick,
    WorksAlone,
    /// When the small model does the talk.
    Save(Saving),
    /// Forget how the person's own words were carried out.
    Forget,
    Home,
    /// Clicking with the eyes.
    Eyes,
    /// It learns their eyes anew.
    TeachEyes,
    ForgetEyes,
    /// The camera of this id.
    Camera(String),
    Quit,
}

/// Clicking with the eyes, for whoever wants it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Eyes {
    pub is_on: bool,
    /// It has learnt their eyes.
    pub knows: bool,
    /// Each by its id and its name.
    pub cameras: Vec<(String, String)>,
    pub used: Option<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    /// Between two groups.
    Gap,
    /// A line that is only there to be read.
    Reads(String),
    Does {
        name: String,
        is_on: bool,
        /// Grey, and nothing happens on a click.
        is_grey: bool,
        pick: Pick,
    },
    /// Opens a menu of its own. `now`: what is chosen there.
    Opens { name: String, now: String, entries: Vec<Entry> },
}

/// All that there is to choose, as it is now.
pub fn entries(state: &State, choices: &Choices, captions: bool, providers: &[Provider], eyes: &Eyes) -> Vec<Entry> {
    let does = |name: &str, is_on, pick| Entry::Does { name: name.into(), is_on, is_grey: false, pick };
    let mut menu = vec![does(if state.hears { "Mute" } else { "Unmute" }, false, Pick::Microphone)];
    if state.hears {
        menu.push(does("Only when I say its name", state.is_aside, Pick::Aside));
    }
    if state.knows_owner {
        menu.push(does("Only my voice", !choices.hears_anybody, Pick::MyVoice));
    }
    menu.push(does("Type instead", false, Pick::Type));
    if !state.reply.is_empty() {
        menu.push(does("Show the last answer", false, Pick::LastAnswer));
    }
    if !state.tasks.is_empty() {
        menu.push(does("Show the tasks", false, Pick::Tasks));
    }
    menu.push(Entry::Gap);

    let used = choices.provider.as_deref();
    let chosen = providers.iter().find(|provider| Some(provider.id.as_str()) == used);
    let now = chosen.map_or_else(|| own_program(used).unwrap_or_default(), |provider| provider.name.clone());
    let there = providers.iter().filter(|provider| provider.installed || Some(provider.id.as_str()) == used);
    let mut ais: Vec<Entry> = there
        .map(|provider| {
            let is_on = Some(provider.id.as_str()) == used;
            does(&provider.name, is_on, Pick::Provider(provider.id.clone()))
        })
        .collect();
    if let (None, Some(name), Some(id)) = (chosen, own_program(used), used) {
        ais.push(does(&name, true, Pick::Provider(id.into())));
    }
    if !ais.is_empty() {
        ais.push(Entry::Gap);
    }
    ais.push(does("More...", false, Pick::More));
    menu.push(Entry::Opens { name: "AI".into(), now, entries: ais });

    if let Some(provider) = chosen.filter(|provider| !provider.models.is_empty()) {
        let model = model(provider, choices);
        let models = provider.models.iter();
        let entries = models.map(|one| does(&one.name, one.id == model, Pick::Model(one.id.clone()))).collect();
        let now = provider.models.iter().find(|one| one.id == model).map_or(String::new(), |one| one.name.clone());
        menu.push(Entry::Opens { name: "Model".into(), now, entries });
    }
    let voice = choices.voice.as_deref().filter(|voice| VOICES.contains(voice)).unwrap_or(VOICES[0]);
    let voices = VOICES.iter().map(|one| does(&capital(one), *one == voice, Pick::Voice(one.to_string()))).collect();
    menu.push(Entry::Opens { name: "Voice".into(), now: capital(voice), entries: voices });
    menu.extend([
        Entry::Gap,
        does("Captions", captions, Pick::Captions),
        Entry::Does {
            name: "May click and type".into(),
            is_on: state.may_click == Some(true),
            is_grey: state.may_click.is_none(),
            pick: Pick::MayClick,
        },
        does("Work without asking", state.works_alone, Pick::WorksAlone),
    ]);
    if !state.usage.is_empty() {
        menu.push(usage(state, choices.provider.as_deref()));
    }
    if state.has_learnt {
        menu.push(does("Forget what you have learnt", false, Pick::Forget));
    }
    menu.extend([
        does("Move to the top centre", false, Pick::Home),
        Entry::Gap,
        does("Click with my eyes", eyes.is_on, Pick::Eyes),
    ]);
    if eyes.knows {
        menu.push(does("Teach it my eyes again...", false, Pick::TeachEyes));
        menu.push(does("Forget my eyes", false, Pick::ForgetEyes));
    }
    menu.extend([cameras(eyes), Entry::Gap, does("Quit Eyeline", false, Pick::Quit)]);
    menu
}

const CAMERA: &str = "Camera";

/// As in Zoom: all of them, with a tick at the one that is used.
pub fn cameras(eyes: &Eyes) -> Entry {
    let one = |(at, (id, name)): (usize, &(String, String))| Entry::Does {
        name: name.clone(),
        is_on: eyes.used == Some(at),
        is_grey: false,
        pick: Pick::Camera(id.clone()),
    };
    let mut entries: Vec<Entry> = eyes.cameras.iter().enumerate().map(one).collect();
    if entries.is_empty() {
        entries.push(Entry::Reads("No camera is connected".into()));
    }
    let now = eyes.used.and_then(|used| eyes.cameras.get(used)).map_or(String::new(), |(_, name)| name.clone());
    Entry::Opens { name: CAMERA.into(), now, entries }
}

pub fn is_of_cameras(entry: &Entry) -> bool {
    matches!(entry, Entry::Opens { name, .. } if name == CAMERA)
}

/// This one is otherwise now, while the menu is open. Which entry it is: nothing else moves under the person's hand.
pub fn renew(menu: &mut [Entry], new: Entry) -> Option<usize> {
    let name = |entry: &Entry| if let Entry::Opens { name, .. } = entry { Some(name.clone()) } else { None };
    let index = menu.iter().position(|entry| name(entry) == name(&new))?;
    (menu[index] != new).then(|| {
        menu[index] = new;
        index
    })
}

/// How much they have used it, how full their plan is, and what makes it less.
pub fn usage(state: &State, provider: Option<&str>) -> Entry {
    let mut entries: Vec<_> = state.usage.iter().cloned().map(Entry::Reads).collect();
    if let Some(now) = state.saving {
        let saves = |name: &str, saving| Entry::Does {
            name: name.into(),
            is_on: now == saving,
            is_grey: false,
            pick: Pick::Save(saving),
        };
        entries.extend([
            Entry::Gap,
            saves("Save usage by itself", Saving::Automatic),
            saves("Always save usage", Saving::Always),
            saves("Never save usage", Saving::Never),
            // One sentence, in lines that the menu has room for.
            Entry::Reads("Saving: a small model does it,".into()),
            // Google's small one does it anyway for whoever has chosen none.
            Entry::Reads(if provider == Some("antigravity") {
                "and not before you have finished speaking.".into()
            } else {
                "and uses about ten times less.".into()
            }),
        ]);
    }
    let is_saving = state.saving == Some(Saving::Always) && state.week.is_empty();
    let now = if is_saving { "Saving".into() } else { state.week.clone() };
    Entry::Opens { name: "Usage".into(), now, entries }
}

/// The model that is used of this AI: the chosen one, or the first.
pub fn model<'a>(provider: &'a Provider, choices: &Choices) -> &'a str {
    let chosen = choices.models.get(&provider.id);
    let known = provider.models.iter().find(|model| Some(&model.id) == chosen);
    known.or(provider.models.first()).map_or("", |model| &model.id)
}

/// The id of a program that is in no list and that the person has named themselves.
pub const OWN: &str = "program:";

fn own_program(id: Option<&str>) -> Option<String> {
    let line = id?.strip_prefix(OWN)?;
    let program = line.split_whitespace().next()?;
    Some(program.rsplit(['/', '\\']).next().unwrap_or(program).to_string())
}

fn capital(name: &str) -> String {
    let mut letters = name.chars();
    letters.next().map_or(String::new(), |first| first.to_uppercase().chain(letters).collect())
}

/// The menu as text, a line for each entry, as a person would read it.
pub fn words(entries: &[Entry]) -> String {
    fn write(entries: &[Entry], depth: usize, text: &mut String) {
        for entry in entries {
            let space = "    ".repeat(depth);
            match entry {
                Entry::Gap => *text += &format!("{space}----\n"),
                Entry::Reads(line) => *text += &format!("{space}    {line}\n"),
                Entry::Does { name, is_on, is_grey, .. } => {
                    let (tick, grey) = (if *is_on { "[x]" } else { "   " }, if *is_grey { " (grey)" } else { "" });
                    *text += &format!("{space}{tick} {name}{grey}\n");
                }
                Entry::Opens { name, now, entries } => {
                    *text += &format!("{space}    {name} >  {now}\n");
                    write(entries, depth + 1, text);
                }
            }
        }
    }
    let mut text = String::new();
    write(entries, 0, &mut text);
    text
}

impl Row {
    fn can_be_chosen(&self) -> bool {
        !matches!(self, Row::Gap | Row::Reads(_) | Row::Does { is_grey: true, .. })
    }
}

/// One list of the menu, as it looks.
#[derive(Clone, Debug, PartialEq)]
pub struct List {
    pub rows: Vec<Row>,
    pub over: Option<usize>,
    /// The most height that it may have. Above it, it scrolls.
    pub most: f64,
    pub scrolled: f64,
    pub taste: Taste,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Row {
    Gap,
    Reads(String),
    Does { name: String, is_on: bool, is_grey: bool },
    Opens { name: String, now: String },
}

const FONT: Font = Font::regular(13.5);
const ROW: f64 = 28.0;
const BETWEEN: f64 = 11.0;
/// Above the first row and below the last one, and beside them.
const EDGE: f64 = 6.0;
/// Before a name, for the tick.
const BEFORE: f64 = 26.0;
const MOST: f64 = 400.0;
const MOST_NOW: f64 = 110.0;

impl From<&Entry> for Row {
    fn from(entry: &Entry) -> Row {
        match entry {
            Entry::Gap => Row::Gap,
            Entry::Reads(line) => Row::Reads(line.clone()),
            Entry::Does { name, is_on, is_grey, .. } => {
                Row::Does { name: name.clone(), is_on: *is_on, is_grey: *is_grey }
            }
            Entry::Opens { name, now, .. } => Row::Opens { name: name.clone(), now: now.clone() },
        }
    }
}

impl List {
    pub fn new(entries: &[Entry], taste: Taste, most: f64) -> List {
        List { rows: entries.iter().map(Row::from).collect(), over: None, most, scrolled: 0.0, taste }
    }

    fn height(row: &Row) -> f64 {
        if *row == Row::Gap { BETWEEN } else { ROW }
    }

    fn whole(&self) -> f64 {
        self.rows.iter().map(List::height).sum()
    }

    pub fn size(&self) -> (f64, f64) {
        let width = |row: &Row| match row {
            Row::Gap => 0.0,
            Row::Reads(name) | Row::Does { name, .. } => lay(name, FONT, None).width,
            Row::Opens { name, now } => {
                lay(name, FONT, None).width + 24.0 + lay(now, FONT, None).width.min(MOST_NOW) + 20.0
            }
        };
        let widest = self.rows.iter().map(width).fold(0.0, f64::max);
        let width = (EDGE + BEFORE + widest + 16.0 + EDGE).clamp(140.0, MOST).ceil();
        (width, (self.whole() + 2.0 * EDGE).min(self.most))
    }

    /// How far it can be scrolled.
    pub fn room(&self) -> f64 {
        (self.whole() + 2.0 * EDGE - self.size().1).max(0.0)
    }

    /// The rows that can be chosen, where they are seen.
    pub fn spots(&self) -> Vec<(Rect, Spot)> {
        let (width, height) = self.size();
        let mut y = EDGE - self.scrolled;
        let mut spots = Vec::new();
        for (index, row) in self.rows.iter().enumerate() {
            let rect = Rect::new(EDGE, y, width - 2.0 * EDGE, List::height(row));
            y = rect.bottom();
            if row.can_be_chosen() && rect.y >= -ROW / 2.0 && rect.bottom() <= height + ROW / 2.0 {
                spots.push((rect, Spot::One(index)));
            }
        }
        spots
    }

    /// Scrolls so far that this row is seen.
    pub fn reveal(&mut self, index: usize) {
        let top: f64 = self.rows.iter().take(index).map(List::height).sum();
        let seen = self.size().1 - 2.0 * EDGE;
        self.scrolled = self.scrolled.min(top).max(top + ROW - seen).clamp(0.0, self.room());
    }

    /// The next row that can be chosen, or the first or last one.
    pub fn step(&self, down: bool) -> Option<usize> {
        let can = |index: &usize| self.rows.get(*index).is_some_and(Row::can_be_chosen);
        let count = self.rows.len();
        match (self.over, down) {
            (Some(over), true) => (over + 1..count).find(can).or(Some(over)),
            (Some(over), false) => (0..over).rev().find(can).or(Some(over)),
            (None, true) => (0..count).find(can),
            (None, false) => (0..count).rev().find(can),
        }
    }

    pub fn draw(&self, dots: f64) -> Canvas {
        let look = Look::new(self.taste);
        let (width, height) = self.size();
        let mut canvas = ground((width, height), 11.0, look, if look.cover == 1.0 { 1.0 } else { 0.97 }, dots);
        let inner = Rect::new(MARGIN + 1.0, MARGIN + 1.0, width - 2.0, height - 2.0);
        canvas.inside(inner, |part| {
            let mut y = EDGE - 1.0 - self.scrolled;
            for (index, row) in self.rows.iter().enumerate() {
                let rect = Rect::new(EDGE - 1.0, y, width - 2.0 * EDGE, List::height(row));
                y = rect.bottom();
                if y > 0.0 && rect.y < height {
                    draw_row(part, row, rect, self.over == Some(index), look);
                }
            }
            // An arrow where there is more.
            if self.room() > 0.0 {
                let more = |part: &mut Canvas, y: f64, up: f32| {
                    part.round(Rect::new(0.0, y, width, 16.0), 0.0, look.surface);
                    arrow(part, (width / 2.0, y + 8.0), (0.0, up), look.quiet);
                };
                if self.scrolled > 0.0 {
                    more(part, 0.0, -1.0);
                }
                if self.scrolled < self.room() {
                    more(part, height - 18.0, 1.0);
                }
            }
        });
        canvas
    }
}

fn draw_row(canvas: &mut Canvas, row: &Row, rect: Rect, is_over: bool, look: Look) {
    let is_over = is_over && row.can_be_chosen();
    if is_over {
        canvas.round(rect, 7.0, look.accent);
    }
    let (ink, quiet) = if is_over { (look.on_accent, fade(look.on_accent, 0.85)) } else { (look.ink, look.quiet) };
    let (_, middle) = rect.middle();
    let top = middle - FONT.line() / 2.0;
    match row {
        Row::Gap => canvas.round(Rect::new(rect.x + 8.0, middle.round(), rect.width - 16.0, 1.0), 0.0, look.edge),
        Row::Reads(line) => {
            canvas.words(&lay_start(line, FONT, rect.width - BEFORE - 10.0), (rect.x + BEFORE, top), quiet);
        }
        Row::Does { name, is_on, is_grey } => {
            let ink = if *is_grey { fade(ink, 0.4) } else { ink };
            if *is_on {
                tick(canvas, (rect.x + 13.0, middle), ink);
            }
            canvas.words(&lay_start(name, FONT, rect.width - BEFORE - 10.0), (rect.x + BEFORE, top), ink);
        }
        Row::Opens { name, now } => {
            canvas.words(&lay(name, FONT, None), (rect.x + BEFORE, top), ink);
            let now = lay_start(now, FONT, MOST_NOW);
            canvas.words(&now, (rect.right() - 24.0 - now.width, top), quiet);
            arrow(canvas, (rect.right() - 12.0, middle), (1.0, 0.0), quiet);
        }
    }
}

/// A small open arrow that points that way.
pub fn arrow(canvas: &mut Canvas, (x, y): (f64, f64), (dx, dy): (f32, f32), colour: tiny_skia::Color) {
    let (x, y) = (x as f32, y as f32);
    let shape = path(|path| {
        path.move_to(x - 1.8 * dx - 3.6 * dy, y - 1.8 * dy - 3.6 * dx);
        path.line_to(x + 1.8 * dx, y + 1.8 * dy);
        path.line_to(x - 1.8 * dx + 3.6 * dy, y - 1.8 * dy + 3.6 * dx);
    });
    canvas.line(&shape, 1.5, colour);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::{sample, usual};

    fn chosen(provider: &str) -> Choices {
        Choices { provider: Some(provider.into()), ..Choices::default() }
    }

    fn told(choices: &Choices, providers: &[Provider]) -> String {
        words(&entries(&State::default(), choices, true, providers, &Eyes::default()))
    }

    #[test]
    fn what_is_used_has_a_tick() {
        let mut choices = chosen("claude");
        choices.models.insert("claude".into(), "claude-opus-5-6".into());
        choices.voice = Some("zoey".into());
        let menu = told(&choices, &sample());
        for line in ["AI >  Claude", "[x] Claude", "Model >  Opus 5.6", "[x] Opus 5.6", "Voice >  Zoey", "[x] Zoey"] {
            assert!(menu.contains(line), "no {line} in\n{menu}");
        }
        // One of each, and the captions.
        assert_eq!(menu.matches("[x]").count(), 4, "{menu}");
    }

    #[test]
    fn a_model_that_is_gone_makes_room_for_the_usual_one() {
        let mut choices = chosen("claude");
        choices.models.insert("claude".into(), "claude-of-long-ago".into());
        assert!(told(&choices, &sample()).contains("[x] Sonnet 5.6"));
    }

    #[test]
    fn the_ai_in_use_stays_in_the_menu_when_it_is_not_found() {
        let menu = told(&chosen("claude"), &usual());
        assert!(menu.contains("[x] Claude") && !menu.contains("ChatGPT"), "{menu}");
    }

    #[test]
    fn a_program_of_ones_own_is_in_the_menu() {
        let menu = told(&chosen("program:/usr/local/bin/my-agent --acp"), &sample());
        assert!(menu.contains("AI >  my-agent") && menu.contains("[x] my-agent"), "{menu}");
        assert!(!menu.contains("Model"), "{menu}");
    }

    #[test]
    fn whether_it_may_click_is_grey_without_an_engine() {
        let list = |may_click| {
            let state = State { may_click, ..State::default() };
            let entries = entries(&state, &chosen("claude"), true, &sample(), &Eyes::default());
            let told = words(&entries);
            let list = List::new(&entries, Taste::default(), 900.0);
            let is_it = |row: &Row| matches!(row, Row::Does { name, .. } if name == "May click and type");
            let index = list.rows.iter().position(is_it).expect("it is in the menu");
            let can = list.spots().iter().any(|(_, spot)| *spot == Spot::One(index));
            (told.contains("[x] May click and type"), can)
        };
        assert_eq!([list(None), list(Some(false)), list(Some(true))], [(false, false), (false, true), (true, true)]);
    }

    #[test]
    fn says_how_much_was_used_and_offers_to_save() {
        let list_of = |provider: &str, saving| {
            let usage = vec!["Today: 81 orders".into(), "Claude has not told how full your plan is".into()];
            let state = State { usage, saving, week: "22 % this week".into(), ..State::default() };
            words(&entries(&state, &chosen(provider), true, &sample(), &Eyes::default()))
        };
        let list = |saving| list_of("claude", saving);
        let menu = list(Some(Saving::Never));
        assert!(menu.contains("Usage >  22 % this week\n") && menu.contains("Today: 81 orders\n"), "{menu}");
        assert!(menu.contains("and uses about ten times less."), "{menu}");
        let menu = list(Some(Saving::Always));
        assert!(menu.contains("Usage >  22 % this week\n"), "whoever saves wants to know it most: {menu}");
        let menu = list_of("antigravity", Some(Saving::Never));
        assert!(menu.contains("and not before you have finished speaking."), "{menu}");
        let names = ["Save usage by itself", "Always save usage", "Never save usage"];
        for (at, saving) in [Saving::Automatic, Saving::Always, Saving::Never].into_iter().enumerate() {
            let menu = list(Some(saving));
            let marks = names.map(|name| menu.contains(&format!("[x] {name}\n")));
            assert_eq!(marks, std::array::from_fn(|index| index == at), "one mark: {menu}");
        }
        assert!(!list(None).contains("ave usage"), "there is no small model");
    }

    /// What does not fit ends in dots.
    #[test]
    fn what_saving_means_can_be_read_to_its_end() {
        let state = State { saving: Some(Saving::Automatic), ..State::default() };
        let Entry::Opens { entries, .. } = usage(&state, None) else { panic!("it opens a menu") };
        let list = List::new(&entries, Taste::default(), 900.0);
        assert!(list.size().0 < MOST, "{}", list.size().0);
    }

    #[test]
    fn the_cameras_are_listed_as_in_zoom() {
        let list = |eyes: &Eyes| words(&entries(&State::default(), &chosen("claude"), true, &sample(), eyes));
        let menu = list(&Eyes::default());
        assert!(menu.contains("    Click with my eyes\n") && !menu.contains("[x] Click with"), "{menu}");
        assert!(menu.contains("Camera >  \n") && menu.contains("No camera is connected"), "{menu}");
        assert!(
            !menu.contains("my eyes again") && !menu.contains("Forget my eyes"),
            "it knows nothing of them: {menu}"
        );
        let cameras = [("usb", "USB Camera"), ("obs", "OBS Virtual Camera")].map(|(id, name)| (id.into(), name.into()));
        let menu = list(&Eyes { is_on: true, knows: true, cameras: cameras.into(), used: Some(1) });
        for line in
            ["[x] Click with my eyes", "Teach it my eyes again...", "Forget my eyes", "Camera >  OBS Virtual Camera"]
        {
            assert!(menu.contains(line), "no {line} in\n{menu}");
        }
        assert!(menu.contains("[x] OBS Virtual Camera") && menu.contains("    USB Camera"), "{menu}");
    }

    #[test]
    fn a_long_menu_can_be_scrolled_to_each_entry() {
        let does = |at: usize| Entry::Does {
            name: format!("Model {at}"),
            is_on: false,
            is_grey: false,
            pick: Pick::Model(at.to_string()),
        };
        let entries: Vec<Entry> = (0..300).map(does).collect();
        let mut list = List::new(&entries, Taste::default(), 500.0);
        assert!(list.size().1 <= 500.0 && list.room() > 1000.0);
        for index in [299, 0, 150] {
            list.reveal(index);
            let seen = list.spots().into_iter().find(|(_, spot)| *spot == Spot::One(index));
            assert!(seen.is_some_and(|(rect, _)| rect.y >= 0.0 && rect.bottom() <= 500.0), "{index}");
        }
    }
}

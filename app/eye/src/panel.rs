//! What is on the screen at any moment, and what the person's hand and keys do there. Nothing here knows of real windows: it
//! is told what happens and when, and says what is to be seen.

use crate::canvas::Canvas;
use crate::captions::Captions;
use crate::chime::Chime;
use crate::choices::Kept;
use crate::clicks::{Large, Mark};
use crate::hand::{self, DropLook, Pointer};
use crate::lesson::{Dark, Dot, Intro};
use crate::line::{Clip, Held, Key, Line};
use crate::look::{GAP, MARGIN, MOST_HANGING, ORB, ORB_MARGIN, PILL, Taste};
use crate::looking::{self, Looking};
use crate::menu::{self, Entry, List, Pick};
use crate::orb::{self, Motion, Sight};
use crate::pieces::{Bubble, Card, Field, Pill, Spot, Touch};
use crate::place::{Rect, Screen, Seat, hang, hangs_down, keep};
use crate::start::{self, Decided, Start};
use crate::state::{Act, Mode, News, Orb, Other, State, Status, loudness};
use parts::{Provider, SignIn, Task};
use std::time::{Duration, Instant};

/// Each has a window of its own that is just as large as what it shows, so that it covers nothing else. The later ones lie above
/// the others.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Piece {
    Orb,
    Pill,
    Card,
    Field,
    Caption,
    Menu,
    Submenu,
    /// What their eyes rest on.
    Mark,
    /// Eyeline's own pointer.
    Hand,
    /// What they can mean with their eyes, over the whole main screen.
    Choice,
    /// The window of the first start, an ordinary one.
    Start,
    /// What clicking with the eyes is, before anything happens. An ordinary window too.
    Intro,
    /// The dark main screen on which their eyes are learnt, and the dot on it.
    Lesson,
    Dot,
}

impl Piece {
    /// Clicks go through to what is behind it.
    pub fn is_only_seen(self) -> bool {
        matches!(self, Piece::Caption | Piece::Hand | Piece::Mark | Piece::Dot)
    }

    /// An ordinary window, with a title by which one can move it.
    pub fn is_plain(self) -> bool {
        matches!(self, Piece::Start | Piece::Intro)
    }

    /// The person types here.
    pub fn takes_keys(self) -> bool {
        matches!(self, Piece::Field | Piece::Start | Piece::Intro | Piece::Lesson)
    }
}

/// How a piece looks. As long as it is the same, nothing has to be drawn.
#[derive(Clone, Debug, PartialEq)]
pub enum View {
    Orb(Sight),
    Pill(Pill),
    Card(Card),
    Field(Field),
    Bubble(Bubble),
    List(List),
    Hand(DropLook),
    Start(Box<Start>),
    Mark(Mark),
    Large(Box<Large>),
    Intro(Box<Intro>),
    Dark(Box<Dark>),
    Dot(Dot),
}

impl View {
    /// Without the room for its shadow.
    pub fn size(&self) -> (f64, f64) {
        match self {
            View::Orb(_) => (ORB, ORB),
            View::Pill(pill) => pill.size(),
            View::Card(card) => card.size(),
            View::Field(_) => Field::SIZE,
            View::Bubble(bubble) => bubble.size(),
            View::List(list) => list.size(),
            View::Hand(_) => (hand::SIDE, hand::SIDE),
            View::Start(start) => start.size(),
            View::Mark(mark) => mark.size(),
            View::Large(large) => large.size,
            View::Intro(intro) => intro.size(),
            View::Dark(dark) => dark.size,
            View::Dot(_) => (Dot::SIDE, Dot::SIDE),
        }
    }

    /// The room for its shadow, on each side.
    pub fn margin(&self) -> f64 {
        match self {
            View::Orb(_) => ORB_MARGIN,
            View::Mark(_) => Mark::MARGIN,
            View::Hand(_) | View::Start(_) | View::Large(_) | View::Intro(_) | View::Dark(_) | View::Dot(_) => 0.0,
            _ => MARGIN,
        }
    }

    /// `dots`: the pixels of a point.
    pub fn draw(&self, dots: f64) -> Canvas {
        match self {
            View::Orb(sight) => orb::draw(sight, dots),
            View::Pill(pill) => pill.draw(dots),
            View::Card(card) => card.draw(dots),
            View::Field(field) => field.draw(dots),
            View::Bubble(bubble) => bubble.draw(dots),
            View::List(list) => list.draw(dots),
            View::Hand(look) => hand::draw(*look, dots),
            View::Start(start) => start.draw(dots),
            View::Mark(mark) => mark.draw(dots),
            View::Large(large) => large.draw(dots),
            View::Intro(intro) => intro.draw(dots),
            View::Dark(dark) => dark.draw(dots),
            View::Dot(dot) => dot.draw(dots),
        }
    }

    /// What can be pressed, from the top left of the piece without its margin.
    pub fn spots(&self) -> Vec<(Rect, Spot)> {
        match self {
            View::Pill(pill) => pill.spots(),
            View::Card(card) => card.spots(),
            View::Field(_) => vec![(Rect::new(0.0, 0.0, Field::SIZE.0, Field::SIZE.1), Spot::Line)],
            View::List(list) => list.spots(),
            View::Start(start) => start.spots(),
            View::Large(large) => large.spots(),
            View::Intro(intro) => intro.spots(),
            View::Dark(dark) => dark.spots(),
            View::Orb(_) | View::Bubble(_) | View::Hand(_) | View::Mark(_) | View::Dot(_) => Vec::new(),
        }
    }
}

/// A piece in its place.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub piece: Piece,
    pub view: View,
    pub screen: Screen,
    /// With the room for its shadow, in points from the top left of the screen.
    pub rect: Rect,
    pub opacity: f32,
}

/// Who has pressed a button of the mouse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    Person,
    /// The engine clicks for the AI. What the person is asked, only the person answers, so nothing here listens to it.
    Engine,
}

/// What the panel wants from the rest of the program.
#[derive(Clone, Debug, PartialEq)]
pub enum Wish {
    Act(Act),
    Save(Kept),
    /// Show this page in the browser.
    Visit(String),
    /// Give the keyboard to this piece.
    Keys(Piece),
    /// Lie above all others again.
    Forward,
    /// Look again which AIs there are.
    Providers,
    Copy(String),
    /// Tell `Panel::write` what is in the clipboard.
    Paste(Piece),
    Chime(Chime),
    /// Open the settings of the system in which programs are allowed to use the camera.
    CameraSettings,
}

/// What the computer is like.
#[derive(Clone, Debug, PartialEq)]
pub struct Surroundings {
    /// The main one first.
    pub screens: Vec<Screen>,
    pub taste: Taste,
    /// Two clicks within this time are a double click.
    pub double: Duration,
    /// How high the main screen is, in centimetres. Some do not say.
    pub high: Option<f64>,
    /// A Wayland desktop, which tells no program where the windows of the others are.
    pub is_wayland: bool,
}

/// How long "Listening", "Muted" and "Say “Eyeline”" are told.
const NEWS: Duration = Duration::from_secs(2);
const LOOKS: Duration = Duration::from_millis(1500);
/// A card takes no click before it has been there for so long: that one was meant for what was there before.
const TOO_NEW: Duration = Duration::from_millis(700);
const ESCAPE: Duration = Duration::from_secs(1);
/// So far, in points, does a hand move that only wants to click.
const DRAG: f64 = 3.0;
/// How long the eye hops when somebody looks for it, twice, and how high.
const HOP: Duration = Duration::from_millis(700);
const HIGH: f64 = 14.0;
const STEP: Duration = Duration::from_millis(16);
/// The pointer may cross other entries on its way to the menu beside them.
const CROSSING: Duration = Duration::from_millis(220);

const ALONE: &str = "Eyeline will click, type, run commands, send and post on its own when you tell it to. It never types \
                     passwords or card numbers, and never buys anything you have not named. Anyone your microphone hears can \
                     give it orders.";

/// The card that stands under the orb.
#[derive(Clone, Debug, PartialEq)]
enum Asks {
    Question {
        id: String,
        text: String,
    },
    Problem(String),
    /// They are signed out of their AI.
    SignIn {
        text: String,
        step: SignIn,
        other: Option<Box<Other>>,
    },
    /// What "Work without asking" means, before it is switched on.
    Alone,
    /// The last answer, to read it again.
    Answer(String),
    /// What goes on in the background.
    Tasks(Vec<Task>),
}

struct Menu {
    entries: Vec<Entry>,
    list: List,
    rect: Rect,
    seat: Screen,
    more: Option<More>,
    /// The entry that opens or closes the menu beside it soon, because the pointer is on it.
    soon: Option<(Option<usize>, Instant)>,
}

struct More {
    /// Of the entry that it belongs to.
    index: usize,
    list: List,
    rect: Rect,
}

/// Where the pointer holds the orb.
#[derive(Clone, Copy)]
struct Hold {
    at: (f64, f64),
    from: (f64, f64),
    moves: bool,
}

pub struct Panel {
    state: State,
    kept: Kept,
    providers: Vec<Provider>,
    around: Surroundings,
    seat: Seat,
    captions: Captions,
    motion: Motion,
    pointer: Pointer,

    /// The person types instead of speaking.
    is_typing: bool,
    line: Line,
    has_keys: bool,

    news_until: Option<Instant>,
    /// What the card asks, and when it can be pressed.
    asks: Option<Asks>,
    asked_until: Instant,
    /// The card about working without asking is there.
    explains: bool,
    rereads: bool,
    /// The card with what goes on in the background is there.
    lists: bool,
    scrolled: f64,

    clicked: Option<Instant>,
    /// The last click has muted it.
    has_muted: bool,
    unmutes: Option<Instant>,
    escapes: Option<Instant>,

    hold: Option<Hold>,
    over: Option<(Piece, Spot)>,
    pressed: Option<(Piece, Spot)>,
    menu: Option<Menu>,
    start: Option<Start>,
    /// The person has not chosen an AI yet and looks at the first window only.
    is_first: bool,
    /// The first window waits for the list of AIs until then, so that it does not change under the eyes of the person.
    looks_until: Option<Instant>,
    /// When it can be answered whether Eyeline may click.
    click_until: Instant,
    /// It hops since then.
    hops: Option<Instant>,
    /// Clicking with the eyes.
    looking: Looking,
    wishes: Vec<Wish>,
}

impl Panel {
    pub fn new(kept: Kept, around: Surroundings, now: Instant) -> Panel {
        let state = State { works_alone: kept.choices.works_alone, ..State::default() };
        let screens = &around.screens;
        let first = screens.first().copied().unwrap_or(NOWHERE);
        let on = kept.screen.and_then(|place| screens.iter().find(|screen| (screen.whole.x, screen.whole.y) == place));
        let seat = match kept.choices.place {
            Some(place) => Seat::left(ORB, place, on.copied().unwrap_or(first)),
            None => Seat::home(ORB, first),
        };
        let is_first = kept.choices.provider.is_none();
        let mut panel = Panel {
            motion: Motion::new(Orb::new(&state), now),
            pointer: Pointer::default(),
            captions: Captions::default(),
            providers: Vec::new(),
            is_typing: false,
            line: Line::default(),
            has_keys: false,
            news_until: None,
            asks: None,
            asked_until: now,
            explains: false,
            rereads: false,
            lists: false,
            scrolled: 0.0,
            clicked: None,
            has_muted: false,
            unmutes: None,
            escapes: None,
            hold: None,
            over: None,
            pressed: None,
            menu: None,
            start: None,
            is_first,
            looks_until: Some(now + LOOKS),
            click_until: now,
            hops: None,
            looking: Looking::default(),
            wishes: vec![Wish::Providers],
            state,
            kept,
            around,
            seat,
        };
        panel.calm();
        if is_first {
            panel.choose_ai();
        }
        panel
    }

    /// What has to be done outside, in this order.
    pub fn wishes(&mut self) -> Vec<Wish> {
        self.wishes.extend(self.looking.wishes());
        std::mem::take(&mut self.wishes)
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    pub fn kept(&self) -> &Kept {
        &self.kept
    }

    pub fn taste(&self) -> Taste {
        self.around.taste
    }

    pub fn around(&self) -> &Surroundings {
        &self.around
    }

    fn act(&mut self, act: Act) {
        self.wishes.push(Wish::Act(act));
    }

    fn save(&mut self) {
        self.wishes.push(Wish::Save(self.kept.clone()));
    }

    // What it hears.

    pub fn hear(&mut self, news: News, now: Instant) {
        match news {
            News::State(state) => self.see(state, now),
            News::Hand(hand) => self.pointer.show(hand, now),
            News::Providers(providers) => {
                if let Some(start) = &mut self.start {
                    start.know(providers.clone());
                }
                (self.providers, self.looks_until) = (providers, None);
            }
            News::Surroundings => {}
            News::Again => self.come_forward(now),
            News::Eyes(news) => {
                self.looking.hear(news, &self.around, now);
                self.renew();
            }
            News::Around { id, things } => self.looking.saw(id, things, now),
            News::Escape => self.looking.escape(),
        }
        self.follow_eyes(now);
    }

    fn see(&mut self, state: State, now: Instant) {
        if state.heard != self.state.heard {
            self.rereads = false;
        }
        let wakes = self.state.mode == Mode::Waking && state.mode != Mode::Waking;
        let listens_otherwise = state.hears != self.state.hears || state.is_aside != self.state.is_aside;
        if (listens_otherwise || wakes) && state.mode != Mode::Waking {
            self.news_until = Some(now + NEWS);
        }
        self.captions.see(&state, now);
        self.state = state;
        self.renew();
        self.motion.show(Orb::new(&self.state), loudness(self.state.level), now);
        self.settle(now);
        self.ask_click(now);
    }

    /// They may have clicked something with their eyes.
    fn follow_eyes(&mut self, now: Instant) {
        for wish in self.looking.wishes() {
            // The hands say that they may not. Here they can be allowed to.
            let is_press = matches!(wish, Wish::Act(Act::Press(_)));
            if is_press && self.state.may_click == Some(false) && self.start.is_none() {
                self.show_click(now);
            }
            self.wishes.push(wish);
        }
    }

    /// Somebody looks for the eye.
    fn come_forward(&mut self, now: Instant) {
        self.wishes.push(Wish::Forward);
        if self.kept.choices.provider.is_none() {
            return self.choose_ai();
        }
        self.news_until = Some(now + NEWS);
        if !self.around.taste.calm {
            self.hops = Some(now);
        }
    }

    /// Asks once whether Eyeline may click and type: after the AI has been chosen, and as soon as there is an engine.
    fn ask_click(&mut self, now: Instant) {
        let is_open = self.state.may_click == Some(false);
        match &self.start {
            Some(start) if start.asks_click() && !is_open => self.start = None,
            None if is_open && !self.kept.asked_click && self.kept.choices.provider.is_some() => self.show_click(now),
            _ => {}
        }
    }

    fn show_click(&mut self, now: Instant) {
        let mut start = Start::new(self.providers.clone(), self.around.taste);
        start.ask_click();
        (self.start, self.click_until) = (Some(start), now + TOO_NEW);
        self.pressed = self.pressed.filter(|(piece, _)| *piece != Piece::Start);
    }

    /// The computer has changed: its screens, or how things should look.
    pub fn surround(&mut self, around: Surroundings) {
        if let Some(seat) = self.seat.again(&around.screens) {
            self.seat = seat;
        }
        self.around = around;
        self.menu = None;
        if let Some(start) = &mut self.start {
            start.taste = self.around.taste;
        }
        self.calm();
    }

    fn calm(&mut self) {
        (self.motion.calm, self.pointer.calm) = (self.around.taste.calm, self.around.taste.calm);
    }

    /// What the card asks now. A new one starts at its beginning, and cannot be pressed at once.
    fn settle(&mut self, now: Instant) {
        self.lists &= !self.state.tasks.is_empty();
        let state = &self.state;
        let asks = if let (Some(question), false) = (&state.question, state.works_alone) {
            Some(Asks::Question { id: question.id.clone(), text: question.text.clone() })
        } else if let Some(problem) = &state.problem {
            let (text, step) = (problem.clone(), state.sign_in);
            Some(match step {
                SignIn::No => Asks::Problem(text),
                _ => Asks::SignIn { text, step, other: state.other.clone() },
            })
        } else if self.explains {
            Some(Asks::Alone)
        } else if self.lists {
            Some(Asks::Tasks(state.tasks.clone()))
        } else if self.rereads && !state.reply.is_empty() {
            Some(Asks::Answer(state.reply.clone()))
        } else {
            None
        };
        if asks != self.asks {
            let same = matches!((&asks, &self.asks), (Some(Asks::Answer(_)), Some(Asks::Answer(_))));
            if !same {
                // The person has just opened the list themselves. But when one is over, the others move up under their hand.
                let is_opened = matches!(asks, Some(Asks::Tasks(_))) && !matches!(self.asks, Some(Asks::Tasks(_)));
                (self.scrolled, self.asked_until) = (0.0, if is_opened { now } else { now + TOO_NEW });
                self.pressed = self.pressed.filter(|(piece, _)| *piece != Piece::Card);
            }
            self.asks = asks;
        }
    }

    // Time.

    /// When something changes, if nobody does anything.
    pub fn next(&self, now: Instant) -> Option<Instant> {
        let is_new = self.asks.is_some() && now < self.asked_until;
        let is_click_new = self.start.as_ref().is_some_and(Start::asks_click) && now < self.click_until;
        let seen = !self.is_first;
        let times = [
            self.motion.next(now).filter(|_| seen),
            self.pointer.next(now),
            self.captions.changes_at(),
            self.news_until,
            self.unmutes,
            self.escapes,
            self.looks_until,
            is_new.then_some(self.asked_until),
            is_click_new.then_some(self.click_until),
            self.hops.map(|_| now + STEP),
            self.looking.next(),
            self.menu.as_ref().and_then(|menu| menu.soon).map(|(_, time)| time),
        ];
        times.into_iter().flatten().min()
    }

    pub fn wake(&mut self, now: Instant) {
        self.captions.wake(now);
        self.motion.follow(now);
        let is_over = |time: &mut Option<Instant>| time.take_if(|time| now >= *time).is_some();
        is_over(&mut self.news_until);
        is_over(&mut self.looks_until);
        self.hops = self.hops.filter(|since| now < *since + HOP);
        if is_over(&mut self.unmutes) {
            self.act(Act::ToggleMicrophone);
        }
        if is_over(&mut self.escapes) {
            self.is_typing = false;
        }
        let soon = self.menu.as_mut().and_then(|menu| menu.soon.take_if(|(_, time)| now >= *time));
        if let Some((index, _)) = soon {
            self.open_more(index);
        }
        self.looking.wake(&self.around, now);
        self.follow_eyes(now);
    }

    // What is to be seen.

    /// Everything in its place, from the orb outwards.
    pub fn scene(&mut self, now: Instant) -> Vec<Shown> {
        let eyes = self.looking.scene(&self.around, |piece| self.touch(piece));
        if self.looking.is_dark() {
            // Nothing may draw their eyes away from the dots.
            return eyes;
        }
        let Seat { screen, orb } = self.seat;
        let (room, taste) = (screen.room(), self.around.taste);
        let mut scene = Vec::new();
        let mut show = |piece, view: View, rect: Rect| {
            let rect = rect.grown(view.margin());
            scene.push(Shown { piece, view, screen, rect, opacity: 1.0 });
        };
        if !self.is_first {
            let down = hangs_down(orb, MOST_HANGING, room);
            // All that hangs from it hops too.
            let orb = orb.moved(0.0, if down { hop(self.hops, now) } else { -hop(self.hops, now) });
            show(Piece::Orb, View::Orb(self.motion.sight(now)), orb);
            // The place of the pill is kept free for it, so that nothing jumps when it comes and goes.
            let mut last = orb;
            if let Some(status) = self.status() {
                let view = View::Pill(Pill { status, touch: self.touch(Piece::Pill), taste });
                let rect = hang(view.size(), orb, last, 0.0, down, room);
                show(Piece::Pill, view, rect);
            }
            if !matches!(self.asks, Some(Asks::Question { .. } | Asks::Problem(_) | Asks::SignIn { .. })) {
                last = last.moved(0.0, if down { PILL } else { -PILL });
            }
            let mut below = |piece, view: View| {
                last = hang(view.size(), orb, last, GAP, down, room);
                show(piece, view, last);
            };
            if let Some(card) = self.card(now) {
                below(Piece::Card, View::Card(card));
            }
            if self.is_typing {
                let field = Field { line: self.line.sight(), has_keys: self.has_keys, taste };
                below(Piece::Field, View::Field(field));
            }
            let caption = self.captions.shown().filter(|_| self.kept.captions);
            if let Some(caption) = caption.filter(|_| !matches!(self.asks, Some(Asks::Answer(_)))) {
                below(Piece::Caption, View::Bubble(Bubble { caption: caption.clone(), taste }));
            }
        }
        if let Some(menu) = &self.menu {
            let view = View::List(menu.list.clone());
            let shown = |piece, view: View, rect: Rect| {
                let rect = rect.grown(view.margin());
                Shown { piece, view, screen: menu.seat, rect, opacity: 1.0 }
            };
            scene.push(shown(Piece::Menu, view, menu.rect));
            if let Some(more) = &menu.more {
                scene.push(shown(Piece::Submenu, View::List(more.list.clone()), more.rect));
            }
        }
        if let Some(drop) = self.pointer.sight(now) {
            let screens = &self.around.screens;
            if let Some(&screen) = screens.iter().find(|screen| screen.whole.holds(drop.tip)) {
                let (x, y) = screen.near(drop.tip);
                let rect = Rect::new(x - hand::SIDE / 2.0, y - hand::SIDE / 2.0, hand::SIDE, hand::SIDE);
                scene.push(Shown {
                    piece: Piece::Hand,
                    view: View::Hand(drop.look),
                    screen,
                    rect,
                    opacity: drop.opacity,
                });
            }
        }
        if let (Some(start), None) = (&self.start, self.looks_until) {
            let mut start = Box::new(start.clone());
            start.is_new = start.asks_click() && now < self.click_until;
            let view = View::Start(start);
            let ((width, height), (x, y)) = (view.size(), room.middle());
            let rect = keep(Rect::new(x - width / 2.0, y - height / 2.0, width, height), room);
            scene.push(Shown { piece: Piece::Start, view, screen, rect, opacity: 1.0 });
        }
        scene.extend(eyes);
        scene
    }

    fn status(&self) -> Option<Status> {
        if self.kept.choices.provider.is_none() {
            return Some(Status { text: "Choose an AI".into(), stops: false, lists: false });
        }
        Status::new(&self.state, self.news_until.is_some())
    }

    fn touch(&self, piece: Piece) -> Touch {
        let over = self.over.filter(|over| over.0 == piece && self.pressed.is_none_or(|pressed| pressed == *over));
        Touch { over: over.map(|(_, spot)| spot), pressed: over.is_some() && over == self.pressed }
    }

    fn card(&self, now: Instant) -> Option<Card> {
        let asks = self.asks.as_ref()?;
        let (text, is_strong, most, weak, strong) = match asks {
            // Long enough that nobody allows a command whose end they have not seen.
            Asks::Question { text, .. } => (text.as_str(), true, 360.0, Some("Don't allow"), Some("Allow")),
            Asks::Problem(text) => (text.as_str(), false, 180.0, None, Some("Try again")),
            Asks::SignIn { text, step: SignIn::Waiting, .. } => (text.as_str(), false, 180.0, Some("Cancel"), None),
            Asks::SignIn { text, .. } => (text.as_str(), false, 180.0, None, None),
            Asks::Alone => (ALONE, false, 360.0, Some("Cancel"), Some("Turn on")),
            Asks::Answer(text) => (text.as_str(), false, 360.0, Some("Close"), None),
            Asks::Tasks(_) => ("", false, 360.0, Some("Close"), None),
        };
        let (mut weak, mut strong) = (weak.map(String::from), strong.map(String::from));
        if let Asks::SignIn { step: SignIn::Needed, other, .. } = asks {
            weak = other.as_ref().map(|other| format!("Use {} instead", other.name));
            strong = Some(format!("Sign in to {}", self.state.mind));
        }
        let list = match asks {
            Asks::Tasks(tasks) => tasks.iter().map(|task| task.name.clone()).collect(),
            _ => Vec::new(),
        };
        // Whoever clicks twice on "Sign in" must not cancel it with that.
        let can_be_wrong =
            weak.is_some() && (strong.is_some() || !list.is_empty() || matches!(asks, Asks::SignIn { .. }));
        let is_new = now < self.asked_until && can_be_wrong;
        Some(Card {
            text: text.trim_end().into(),
            list,
            is_strong,
            most,
            scrolled: self.scrolled,
            weak,
            strong,
            is_stacked: matches!(asks, Asks::SignIn { .. }),
            is_new,
            touch: self.touch(Piece::Card),
            taste: self.around.taste,
        })
    }

    /// What lies at this place of a piece, counted from the top left of its window.
    fn spot(&mut self, piece: Piece, (x, y): (f64, f64), now: Instant) -> Option<Spot> {
        let shown = self.scene(now).into_iter().find(|shown| shown.piece == piece)?;
        let place = (x - shown.view.margin(), y - shown.view.margin());
        shown.view.spots().into_iter().find(|(rect, _)| rect.holds(place)).map(|(_, spot)| spot)
    }

    // The person's hand. Places are in points: `at` from the top left of the window, `pointer` in the desktop.

    pub fn press(&mut self, piece: Piece, at: (f64, f64), pointer: (f64, f64), by: By, now: Instant) {
        if by == By::Engine {
            self.pressed = None;
            return;
        }
        if self.menu.is_some() && !matches!(piece, Piece::Menu | Piece::Submenu) {
            self.menu = None;
            return;
        }
        if piece == Piece::Orb {
            let at = (at.0 - ORB_MARGIN, at.1 - ORB_MARGIN);
            // Only the round part, and not its shadow.
            if is_round(at) {
                self.hold = Some(Hold { at, from: pointer, moves: false });
            }
            return;
        }
        let spot = self.spot(piece, at, now);
        self.over = spot.map(|spot| (piece, spot));
        self.pressed = self.over;
        if spot == Some(Spot::Line) {
            self.point(piece, at.0, false, now);
        }
        self.tell_start();
    }

    /// `pointer`: where it is in the desktop, for as long as something is held.
    pub fn moved(&mut self, piece: Piece, at: (f64, f64), pointer: (f64, f64), now: Instant) {
        if let Some(hold) = &mut self.hold {
            let unit = self.seat.screen.unit;
            let far = (pointer.0 - hold.from.0).hypot(pointer.1 - hold.from.1) / unit;
            hold.moves |= far > DRAG;
            if hold.moves {
                self.seat = self.seat.follow(pointer, hold.at, &self.around.screens);
            }
            return;
        }
        if self.pressed == Some((piece, Spot::Line)) {
            return self.point(piece, at.0, true, now);
        }
        let spot = self.spot(piece, at, now);
        self.over = spot.map(|spot| (piece, spot));
        self.hover(piece, spot, now);
        self.tell_start();
    }

    pub fn left(&mut self, piece: Piece) {
        self.over = self.over.filter(|over| over.0 != piece);
        if let Some(menu) = &mut self.menu {
            // The entry whose menu is open stays marked.
            let stays = menu.more.as_ref().map(|more| more.index);
            match (piece, &mut menu.more) {
                (Piece::Menu, _) => menu.list.over = stays,
                (Piece::Submenu, Some(more)) => more.list.over = None,
                _ => {}
            }
        }
        self.tell_start();
    }

    pub fn release(&mut self, piece: Piece, at: (f64, f64), now: Instant) {
        if let Some(hold) = self.hold.take() {
            if hold.moves {
                self.keep_place();
            } else {
                self.click(now);
            }
            return;
        }
        let spot = self.spot(piece, at, now).map(|spot| (piece, spot));
        let pressed = self.pressed.take();
        self.tell_start();
        if let (Some((piece, spot)), true) = (spot, spot == pressed) {
            self.pick(piece, spot, now);
        }
    }

    /// The left button has been pressed twice there.
    pub fn twice(&mut self, piece: Piece) {
        match piece {
            Piece::Field => self.line.select_word(),
            Piece::Start if self.over == Some((Piece::Start, Spot::Line)) => {
                self.start.iter_mut().for_each(|start| start.line.select_word());
            }
            _ => {}
        }
    }

    /// The wheel has been turned by so many points.
    pub fn wheel(&mut self, piece: Piece, by: f64, now: Instant) {
        match (piece, &mut self.menu, &mut self.start) {
            (Piece::Card, ..) => {
                let room = self.card(now).map_or(0.0, |card| card.room());
                self.scrolled = (self.scrolled + by).clamp(0.0, room);
            }
            (Piece::Menu, Some(menu), _) => menu.list.scrolled = (menu.list.scrolled + by).clamp(0.0, menu.list.room()),
            (Piece::Submenu, Some(Menu { more: Some(more), .. }), _) => {
                more.list.scrolled = (more.list.scrolled + by).clamp(0.0, more.list.room());
            }
            (Piece::Start, _, Some(start)) => start.scroll(by),
            _ => {}
        }
    }

    /// The pointer is over something to type in.
    pub fn is_over_line(&self) -> bool {
        matches!(self.over, Some((_, Spot::Line)))
    }

    fn point(&mut self, piece: Piece, x: f64, selects: bool, _now: Instant) {
        match piece {
            Piece::Field => {
                let words = Field::WORDS;
                self.line.point(x - MARGIN - words.x, words.width, Field::FONT, selects);
                self.wishes.push(Wish::Keys(Piece::Field));
            }
            Piece::Start => {
                if let Some(start) = &mut self.start
                    && let Some(words) = start.words()
                {
                    start.line.point(x - words.x, words.width, start::FONT, selects);
                }
            }
            _ => {}
        }
    }

    fn tell_start(&mut self) {
        let touch = self.touch(Piece::Start);
        if let Some(start) = &mut self.start {
            start.touch = touch;
        }
    }

    /// A click mutes at once. It unmutes only when no second click follows, since two clicks mean typing: whoever is muted
    /// must not be heard because they wanted to type.
    fn click(&mut self, now: Instant) {
        if self.kept.choices.provider.is_none() {
            return self.choose_ai();
        }
        let is_second = self.clicked.take().is_some_and(|last| now < last + self.around.double);
        self.unmutes = None;
        if is_second {
            if std::mem::take(&mut self.has_muted) {
                self.act(Act::ToggleMicrophone);
            }
            return self.type_instead();
        }
        self.clicked = Some(now);
        self.has_muted = self.state.hears;
        if self.state.hears {
            self.act(Act::ToggleMicrophone);
        } else {
            self.unmutes = Some(now + self.around.double);
        }
    }

    fn pick(&mut self, piece: Piece, spot: Spot, now: Instant) {
        match (piece, spot) {
            (Piece::Pill, Spot::Stop) => self.stop(),
            (Piece::Pill, Spot::Tasks) => {
                self.lists = !self.lists;
                self.settle(now);
            }
            (Piece::Card, Spot::One(index)) => {
                if let Some(Asks::Tasks(tasks)) = &self.asks
                    && let Some(task) = tasks.get(index)
                {
                    self.act(Act::StopTask(task.id.clone()));
                }
            }
            (Piece::Card, Spot::Weak | Spot::Strong) => self.answer(spot == Spot::Strong, now),
            (Piece::Menu | Piece::Submenu, Spot::One(index)) => self.choose(piece, index, now),
            (Piece::Start, spot) => {
                let decided = self.start.as_mut().and_then(|start| start.press(spot, &self.kept.choices));
                self.decide(decided, now);
            }
            (Piece::Intro | Piece::Lesson | Piece::Choice, spot) => {
                let decided = self.looking.pick(piece, spot, &self.around, now);
                self.decide_eyes(decided, now);
            }
            _ => {}
        }
    }

    fn decide_eyes(&mut self, decided: Option<looking::Decided>, now: Instant) {
        match decided {
            Some(looking::Decided::Camera(id)) => self.keep_camera(id),
            Some(looking::Decided::Settings) => self.wishes.push(Wish::CameraSettings),
            None => {}
        }
        self.follow_eyes(now);
    }

    fn keep_camera(&mut self, id: String) {
        if self.kept.camera.as_ref() != Some(&id) {
            self.kept.camera = Some(id);
            self.save();
        }
    }

    fn answer(&mut self, yes: bool, now: Instant) {
        match self.asks.clone() {
            Some(Asks::Question { id, .. }) => self.act(Act::Answer { id, allow: yes }),
            Some(Asks::Problem(_)) => self.act(Act::Retry),
            Some(Asks::SignIn { step: SignIn::Waiting, .. }) => self.act(Act::CancelSignIn),
            Some(Asks::SignIn { .. }) if yes => self.act(Act::SignIn),
            Some(Asks::SignIn { other, .. }) => {
                if let Some(Other { id, .. }) = other.as_deref().cloned() {
                    let model = self.kept.choices.models.get(&id).cloned().unwrap_or_default();
                    self.use_ai(id, model);
                }
            }
            Some(Asks::Alone) => {
                self.explains = false;
                if yes {
                    self.kept.knows_alone = true;
                    self.work_alone(true);
                }
            }
            Some(Asks::Answer(_)) => self.rereads = false,
            Some(Asks::Tasks(_)) => self.lists = false,
            None => {}
        }
        self.settle(now);
    }

    fn work_alone(&mut self, on: bool) {
        self.kept.choices.works_alone = on;
        self.save();
        self.act(Act::WorksAlone(on));
    }

    fn stop(&mut self) {
        self.captions.clear();
        self.act(Act::Stop);
    }

    fn keep_place(&mut self) {
        let Seat { screen, orb } = self.seat;
        self.kept.choices.place = Some((orb.x, orb.y));
        self.kept.screen = Some((screen.whole.x, screen.whole.y));
        self.save();
    }

    // The keyboard.

    /// The keys go to this piece now, or not any more.
    pub fn keys(&mut self, piece: Piece, has: bool) {
        match piece {
            Piece::Intro if has => self.looking.has_keys(),
            Piece::Field => {
                self.has_keys = has;
                // Whoever has written something finds it again.
                if !has && self.line.is_empty() {
                    self.is_typing = false;
                }
            }
            Piece::Start => self.start.iter_mut().for_each(|start| start.has_keys = has),
            _ => {}
        }
        if piece == Piece::Start && has {
            // The person may have got one of the others meanwhile.
            self.wishes.push(Wish::Providers);
        }
    }

    pub fn write(&mut self, piece: Piece, text: &str) {
        if let Some(line) = self.line(piece) {
            line.write(text);
        }
    }

    /// An input method is still writing this.
    pub fn compose(&mut self, piece: Piece, text: &str) {
        if let Some(line) = self.line(piece) {
            line.compose(text);
        }
    }

    fn line(&mut self, piece: Piece) -> Option<&mut Line> {
        match piece {
            Piece::Field => Some(&mut self.line),
            Piece::Start => self.start.as_mut().map(|start| &mut start.line),
            _ => None,
        }
    }

    /// Where the cursor of the line is, from the top left of the window: an input method shows its words there.
    pub fn cursor(&self, piece: Piece) -> Option<Rect> {
        let (words, x, line) = match piece {
            Piece::Field => {
                let words = Field::WORDS.moved(MARGIN, MARGIN);
                (words, self.line.sight().cursor(words.width, Field::FONT), Field::FONT.line())
            }
            Piece::Start => {
                let start = self.start.as_ref()?;
                let words = start.words()?;
                (words, start.line.sight().cursor(words.width, start::FONT), start::FONT.line())
            }
            _ => return None,
        };
        Some(Rect::new(words.x + x, words.middle().1 - line / 2.0, 2.0, line))
    }

    pub fn key(&mut self, piece: Piece, key: Key, held: Held, now: Instant) {
        if self.menu.is_some() {
            return self.menu_key(key, now);
        }
        let clip = match piece {
            Piece::Field => match key {
                Key::Enter => return self.send(),
                Key::Escape => return self.escape(now),
                _ => self.line.press(key, held),
            },
            Piece::Start => {
                let Some(start) = &mut self.start else { return };
                let (decided, clip) = start.key(key, held, &self.kept.choices);
                self.decide(decided, now);
                clip
            }
            Piece::Intro | Piece::Lesson => {
                let decided = self.looking.key(piece, key, &self.around, now);
                self.decide_eyes(decided, now);
                None
            }
            _ => None,
        };
        match clip {
            Some(Clip::Copy(text)) => self.wishes.push(Wish::Copy(text)),
            Some(Clip::Paste) => self.wishes.push(Wish::Paste(piece)),
            None => {}
        }
    }

    fn send(&mut self) {
        let text = self.line.text().trim().to_string();
        if text.is_empty() {
            return;
        }
        (self.line, self.is_typing, self.escapes) = (Line::default(), false, None);
        self.act(Act::Send(text));
    }

    /// Once closes the field, twice within a second stops. The field waits for the second one only while there is something
    /// to stop, because the keys go to another app as soon as it is closed.
    fn escape(&mut self, now: Instant) {
        if self.escapes.take().is_some() {
            self.is_typing = false;
            self.stop();
        } else if self.status().is_some_and(|status| status.stops) || self.state.mode == Mode::Asking {
            self.escapes = Some(now + ESCAPE);
        } else {
            self.is_typing = false;
        }
    }

    fn type_instead(&mut self) {
        (self.is_typing, self.escapes) = (true, None);
        // Only now. Later the person may have gone on in another app, with a draft left here.
        self.wishes.push(Wish::Keys(Piece::Field));
    }

    // The menu.

    /// The person has clicked on the orb with the right button. The menu hangs from it, and does not cover it.
    pub fn open_menu(&mut self) {
        let Seat { screen: seat, orb } = self.seat;
        let entries = self.entries();
        let room = seat.room();
        let list = List::new(&entries, self.around.taste, room.height - 2.0 * GAP);
        let (width, height) = list.size();
        let (below, above) = (orb.bottom() + GAP / 2.0, orb.y - GAP / 2.0 - height);
        let y = if below + height > room.bottom() && above >= room.y { above } else { below };
        let rect = keep(Rect::new(orb.x, y, width, height), room);
        self.menu = Some(Menu { entries, list, rect, seat, more: None, soon: None });
        (self.hold, self.unmutes) = (None, None);
    }

    fn entries(&self) -> Vec<Entry> {
        let Kept { choices, captions, .. } = &self.kept;
        menu::entries(&self.state, choices, *captions, &self.providers, &self.looking.menu())
    }

    /// It has been looked which cameras there are, or how full the week is, and the menu is open.
    fn renew(&mut self) {
        if self.menu.is_none() {
            return;
        }
        let news =
            [menu::cameras(&self.looking.menu()), menu::usage(&self.state, self.kept.choices.provider.as_deref())];
        news.into_iter().for_each(|new| self.renew_entry(new));
    }

    fn renew_entry(&mut self, new: Entry) {
        let Some(menu) = &mut self.menu else { return };
        let Some(index) = menu::renew(&mut menu.entries, new) else { return };
        menu.list.rows[index] = menu::Row::from(&menu.entries[index]);
        let (width, height) = menu.list.size();
        menu.rect = keep(Rect { width, height, ..menu.rect }, menu.seat.room());
        if menu.more.as_ref().is_some_and(|more| more.index == index) {
            self.show_more(index);
        }
    }

    pub fn has_menu(&self) -> bool {
        self.menu.is_some()
    }

    /// The person has clicked elsewhere, or gone to another app.
    pub fn close_menu(&mut self) {
        self.menu = None;
    }

    fn hover(&mut self, piece: Piece, spot: Option<Spot>, now: Instant) {
        let Some(menu) = &mut self.menu else { return };
        let index = match spot {
            Some(Spot::One(index)) => Some(index),
            _ => None,
        };
        if piece == Piece::Submenu {
            menu.soon = None;
            if let Some(more) = &mut menu.more {
                more.list.over = index;
                menu.list.over = Some(more.index);
            }
            return;
        }
        if piece != Piece::Menu || index == menu.list.over && menu.soon.is_none() {
            return;
        }
        menu.list.over = index.or(menu.more.as_ref().map(|more| more.index));
        let opens = index.filter(|&index| matches!(menu.entries.get(index), Some(Entry::Opens { .. })));
        let open = menu.more.as_ref().map(|more| more.index);
        if index.is_none() || opens == open {
            menu.soon = None;
        } else if open.is_none() {
            self.open_more(opens);
        } else if menu.soon.is_none_or(|(soon, _)| soon != opens) {
            menu.soon = Some((opens, now + CROSSING));
        }
    }

    /// Opens the menu that belongs to this entry, and closes any other.
    fn open_more(&mut self, index: Option<usize>) {
        let Some(menu) = &mut self.menu else { return };
        menu.more = None;
        let Some(index) = index else { return };
        if menu.entries.get(index).is_some_and(menu::is_of_cameras) {
            // One may have been plugged in.
            self.looking.ask();
        }
        self.show_more(index);
    }

    fn show_more(&mut self, index: usize) {
        let taste = self.around.taste;
        let Some(menu) = &mut self.menu else { return };
        let Some(Entry::Opens { entries, .. }) = menu.entries.get(index) else { return };
        let room = menu.seat.room();
        let mut list = List::new(entries, taste, room.height - 2.0 * GAP);
        if let Some(on) = list.rows.iter().position(|row| matches!(row, menu::Row::Does { is_on: true, .. })) {
            list.reveal(on);
        }
        let row = menu.list.spots().into_iter().find(|(_, spot)| *spot == Spot::One(index)).map(|(rect, _)| rect.y);
        let (width, height) = list.size();
        let right = menu.rect.right() - 4.0;
        let x = if right + width <= room.right() { right } else { menu.rect.x - width + 4.0 };
        let rect = keep(Rect::new(x, menu.rect.y + row.unwrap_or(0.0) - 6.0, width, height), room);
        menu.list.over = Some(index);
        menu.more = Some(More { index, list, rect });
    }

    fn choose(&mut self, piece: Piece, index: usize, now: Instant) {
        let Some(menu) = &self.menu else { return };
        let entry = match (piece, &menu.more) {
            (Piece::Submenu, Some(more)) => match menu.entries.get(more.index) {
                Some(Entry::Opens { entries, .. }) => entries.get(index),
                _ => None,
            },
            _ => menu.entries.get(index),
        };
        match entry.cloned() {
            Some(Entry::Does { pick, is_on, is_grey: false, .. }) => {
                self.menu = None;
                self.follow(pick, is_on, now);
            }
            Some(Entry::Opens { .. }) => self.open_more(Some(index)),
            Some(Entry::Gap | Entry::Reads(_) | Entry::Does { .. }) | None => {}
        }
    }

    /// A key may come from a program that types. So it cannot let Eyeline click, but only bring the question.
    fn choose_by_key(&mut self, piece: Piece, index: usize, now: Instant) {
        let entry = self.menu.as_ref().and_then(|menu| menu.entries.get(index));
        if piece == Piece::Menu && matches!(entry, Some(Entry::Does { pick: Pick::MayClick, is_on: false, .. })) {
            self.menu = None;
            return self.show_click(now);
        }
        self.choose(piece, index, now);
    }

    fn follow(&mut self, pick: Pick, is_on: bool, now: Instant) {
        match pick {
            Pick::Microphone => self.act(Act::ToggleMicrophone),
            Pick::Aside => self.act(Act::Aside(!is_on)),
            Pick::MyVoice => {
                self.kept.choices.hears_anybody = is_on;
                self.save();
                self.act(Act::HearsAnybody(is_on));
            }
            Pick::Type => self.type_instead(),
            Pick::LastAnswer => self.rereads = !self.rereads,
            Pick::Tasks => self.lists = !self.lists,
            Pick::More => self.choose_ai(),
            // The one that is on stays as it is.
            Pick::Provider(_) | Pick::Model(_) | Pick::Voice(_) if is_on => {}
            Pick::Provider(id) => {
                let provider = self.providers.iter().find(|provider| provider.id == id);
                let model = provider.map_or(String::new(), |one| menu::model(one, &self.kept.choices).to_string());
                self.use_ai(id, model);
            }
            Pick::Model(model) => {
                if let Some(provider) = self.kept.choices.provider.clone() {
                    self.use_ai(provider, model);
                }
            }
            Pick::Voice(voice) => {
                self.kept.choices.voice = Some(voice.clone());
                self.save();
                self.act(Act::Speak(voice));
            }
            Pick::Captions => {
                self.kept.captions = !self.kept.captions;
                self.save();
            }
            // Off by whatever chooses it, but on only by the person's own hand. See `choose_by_key`.
            Pick::MayClick => self.act(Act::MayClick(!is_on)),
            // The first time, a card says what it means before it is on.
            Pick::WorksAlone if self.state.works_alone || self.kept.knows_alone => {
                self.work_alone(!self.state.works_alone);
            }
            Pick::WorksAlone => self.explains = true,
            Pick::Save(saving) => {
                self.kept.choices.saving = saving;
                self.save();
                self.act(Act::Save(saving));
            }
            Pick::Forget => self.act(Act::ForgetHabits),
            Pick::Home => {
                self.seat = Seat::home(ORB, self.seat.screen);
                (self.kept.choices.place, self.kept.screen) = (None, None);
                self.save();
            }
            // Without an AI there is no conversation yet, and so nobody who clicks.
            Pick::Eyes | Pick::TeachEyes if self.kept.choices.provider.is_none() => self.choose_ai(),
            Pick::Eyes => self.looking.toggle(&self.around, now),
            Pick::TeachEyes => self.looking.teach(&self.around),
            Pick::ForgetEyes => self.looking.forget(),
            Pick::Camera(_) if is_on => {}
            Pick::Camera(id) => {
                self.keep_camera(id.clone());
                self.looking.choose(id, now);
            }
            Pick::Quit => self.act(Act::Quit),
        }
        self.settle(now);
    }

    pub fn menu_key(&mut self, key: Key, now: Instant) {
        let Some(menu) = &mut self.menu else { return };
        let is_more = menu.more.as_ref().is_some_and(|more| more.list.over.is_some());
        let list = match &mut menu.more {
            Some(more) if is_more => &mut more.list,
            _ => &mut menu.list,
        };
        let piece = if is_more { Piece::Submenu } else { Piece::Menu };
        match key {
            Key::Down | Key::Up | Key::Tab => {
                list.over = list.step(key != Key::Up);
                if let Some(over) = list.over {
                    list.reveal(over);
                }
                if !is_more {
                    (menu.more, menu.soon) = (None, None);
                }
            }
            Key::Right | Key::Enter => {
                let Some(over) = list.over else { return };
                let opens = !is_more && matches!(menu.entries.get(over), Some(Entry::Opens { .. }));
                if opens {
                    self.open_more(Some(over));
                    if let Some(more) = self.menu.as_mut().and_then(|menu| menu.more.as_mut()) {
                        let on =
                            more.list.rows.iter().position(|row| matches!(row, menu::Row::Does { is_on: true, .. }));
                        more.list.over = on.or(more.list.step(true));
                    }
                } else if key == Key::Enter {
                    self.choose_by_key(piece, over, now);
                }
            }
            Key::Left | Key::Escape if is_more => menu.more = None,
            Key::Escape => self.menu = None,
            _ => {}
        }
    }

    // Which AI.

    fn choose_ai(&mut self) {
        if self.start.as_ref().is_none_or(Start::asks_click) {
            self.start = Some(Start::new(self.providers.clone(), self.around.taste));
        }
        self.wishes.extend([Wish::Keys(Piece::Start), Wish::Providers]);
    }

    /// The window is closed, by the person too. Whoever closes the question whether Eyeline may click has answered it.
    pub fn close_start(&mut self) {
        let start = self.start.take();
        self.is_first = false;
        if start.is_some_and(|start| start.asks_click()) && !self.kept.asked_click {
            self.kept.asked_click = true;
            self.save();
        }
    }

    /// The person has closed this window by its title.
    pub fn close(&mut self, piece: Piece) {
        match piece {
            Piece::Start => self.close_start(),
            Piece::Intro | Piece::Lesson => self.looking.leave(),
            _ => {}
        }
    }

    fn decide(&mut self, decided: Option<Decided>, now: Instant) {
        match decided {
            Some(Decided::Use { provider, model }) => {
                self.close_start();
                self.use_ai(provider, model);
                self.ask_click(now);
            }
            Some(Decided::MayClick(yes)) => {
                self.close_start();
                if yes {
                    self.act(Act::MayClick(true));
                }
            }
            Some(Decided::Visit(site)) => self.wishes.push(Wish::Visit(site)),
            None => {}
        }
    }

    fn use_ai(&mut self, provider: String, model: String) {
        let choices = &mut self.kept.choices;
        choices.provider = Some(provider.clone());
        if model.is_empty() {
            choices.models.remove(&provider);
        } else {
            choices.models.insert(provider.clone(), model.clone());
        }
        self.save();
        self.act(Act::Use { provider, model });
    }
}

/// Before the system has told of any screen.
pub const NOWHERE: Screen = Screen {
    whole: Rect::new(0.0, 0.0, 1280.0, 800.0),
    area: Rect::new(0.0, 0.0, 1280.0, 800.0),
    unit: 1.0,
    dots: 1.0,
};

/// How far it is from its place, away from the edge of the screen.
fn hop(since: Option<Instant>, now: Instant) -> f64 {
    let Some(since) = since else { return 0.0 };
    let gone = now.saturating_duration_since(since).as_secs_f64() / HOP.as_secs_f64();
    if gone >= 1.0 {
        return 0.0;
    }
    // The second time only half as high.
    let (high, part) = if gone < 0.6 { (HIGH, gone / 0.6) } else { (HIGH / 2.0, (gone - 0.6) / 0.4) };
    (high * (part * std::f64::consts::PI).sin()).round()
}

/// Only the round part of the orb takes clicks.
pub fn is_round((x, y): (f64, f64)) -> bool {
    (x - ORB / 2.0).hypot(y - ORB / 2.0) <= ORB / 2.0 + 1.0
}

#[cfg(test)]
#[path = "panel_tests.rs"]
mod tests;

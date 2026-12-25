//! Clicking with the eyes, with everything around it: the switch, the small window that comes first, the minute of learning on the
//! dark screen, and the mark. The same as `bar/Sources/Panel/Looking.swift`. It has no camera: it hears what the part that has
//! one tells, and says what that is to do.

use crate::chime::Chime;
use crate::clicks::{EyeClicks, Mark, Want};
use crate::lesson::{Dark, Dot, Intro, Main, Note, Page, far, hint, loose, says};
use crate::line::Key;
use crate::menu;
use crate::panel::{Piece, Shown, Surroundings, View, Wish};
use crate::pieces::{Spot, Touch};
use crate::place::{Rect, Screen, keep};
use crate::state::Act;
use eye_core::{System, Things};
use eye_gaze::Picture;
use eye_gaze::lesson::{self, Hint, Verdict};
use eye_gaze::service::{News, Order, Sight, Status};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The cameras are being looked for. After so long it goes on without knowing them.
const LOOKING_TAKES: Duration = Duration::from_secs(1);
/// If the camera cannot be used, that shows so soon after it was switched on.
const TROUBLE_SHOWS: Duration = Duration::from_secs(12);
/// The first dot is there by then, or none will come.
const LESSON_BEGINS: Duration = Duration::from_secs(6);

#[derive(Default)]
pub struct Looking {
    status: Status,
    /// The person has switched it on. It is off after every start: a camera must not go on by itself.
    is_on: bool,
    since: Option<Instant>,
    window: Option<Window>,
    /// They want it on, and it is being looked which cameras there are. By then it is decided whether it has to learn their eyes
    /// first.
    decides: Option<Instant>,
    /// They have just chosen this camera, while it was on.
    chosen: Option<(String, Instant)>,
    picture: Option<Arc<Picture>>,
    clicks: EyeClicks,
    wishes: Vec<Wish>,
}

enum Window {
    Intro {
        /// The list of the cameras is open, and the keys have marked this one.
        list: Option<Option<usize>>,
        /// It knows their eyes, and the window only tells what is wrong with the camera. It goes when that is over.
        is_for_trouble: bool,
    },
    Lesson {
        /// The camera by which it learns.
        turn: u64,
        page: Option<lesson::Page>,
        hint: Option<Hint>,
        /// Until then the first dot has to come.
        until: Option<Instant>,
        is_dead: bool,
    },
}

/// What a button on the dark screen does.
#[derive(Clone, Copy, PartialEq)]
enum Does {
    Leave,
    Again,
    Use,
}

type Button = (&'static str, Does);

/// What the panel has to do for it.
#[derive(Clone, Debug, PartialEq)]
pub enum Decided {
    /// Keep that they want this camera.
    Camera(String),
    /// Open the settings of the system where the camera is allowed.
    Settings,
}

impl Looking {
    pub fn wishes(&mut self) -> Vec<Wish> {
        for want in self.clicks.wants() {
            self.wishes.push(match want {
                Want::Look(id) => Wish::Act(Act::LookAround(id)),
                Want::Press(thing) => Wish::Act(Act::Press(thing)),
                Want::Learn { guess, real, trust } => Wish::Act(Act::Eyes(Order::Correct { guess, real, trust })),
                Want::LooksAt(thing) => Wish::Act(Act::LooksAt(thing)),
                Want::Tap => Wish::Chime(Chime::Tap),
            });
        }
        std::mem::take(&mut self.wishes)
    }

    fn order(&mut self, order: Order) {
        self.wishes.push(Wish::Act(Act::Eyes(order)));
    }

    /// Everything else has to go: the dots need the whole screen, and nothing beside them.
    pub fn is_dark(&self) -> bool {
        matches!(self.window, Some(Window::Lesson { .. }))
    }

    // The menu.

    pub fn menu(&self) -> menu::Eyes {
        let cameras = self.status.cameras.iter().map(|camera| (camera.id.clone(), camera.name.clone())).collect();
        let is_on = self.is_on && self.window.is_none();
        menu::Eyes { is_on, knows: self.status.knows, cameras, used: self.used() }
    }

    fn used(&self) -> Option<usize> {
        self.status.cameras.iter().position(|camera| Some(&camera.id) == self.status.used.as_ref())
    }

    /// Somebody wants to see the list of the cameras. None goes on because of that.
    pub fn ask(&mut self) {
        self.order(Order::Look);
    }

    pub fn toggle(&mut self, around: &Surroundings, now: Instant) {
        // Its window is open: they look for it, and do not want to be rid of it.
        if self.window.is_some() {
            return self.come_forward(around);
        }
        if self.is_on || self.decides.is_some() {
            return self.switch_off();
        }
        if self.status.knows && !self.status.knows_here && !around.is_wayland {
            // Their camera may have been plugged in since.
            self.ask();
            self.decides = Some(now + LOOKING_TAKES);
        } else {
            self.begin(around, now);
        }
    }

    fn begin(&mut self, around: &Surroundings, now: Instant) {
        self.decides = None;
        if self.status.knows_here && !around.is_wayland {
            self.clicks.end();
            (self.is_on, self.since) = (true, Some(now));
            return self.order(Order::Start);
        }
        // It knows their eyes by a camera that is not there.
        self.open(self.status.knows && self.status.used.is_none(), around);
    }

    /// It learns their eyes, also anew.
    pub fn teach(&mut self, around: &Surroundings) {
        if self.window.is_some() { self.come_forward(around) } else { self.open(false, around) }
    }

    fn open(&mut self, is_for_trouble: bool, around: &Surroundings) {
        self.clicks.end();
        self.decides = None;
        self.window = Some(Window::Intro { list: None, is_for_trouble });
        self.come_forward(around);
        if !around.is_wayland {
            self.order(Order::Mirror(true));
        }
    }

    /// The camera goes on, or starts if it has stopped.
    fn come_forward(&mut self, around: &Surroundings) {
        let piece = if self.is_dark() { Piece::Lesson } else { Piece::Intro };
        self.wishes.extend([Wish::Forward, Wish::Keys(piece)]);
        // Where it cannot work, nobody needs the camera.
        if !around.is_wayland {
            self.is_on = true;
            self.order(Order::Start);
        }
    }

    pub fn forget(&mut self) {
        self.leave();
        self.order(Order::Forget);
    }

    fn switch_off(&mut self) {
        self.clicks.end();
        (self.is_on, self.since, self.decides, self.chosen, self.picture) = (false, None, None, None, None);
        self.order(Order::Stop);
    }

    /// As in Zoom: the picture is that of the new one at once. Choosing one does not switch it on.
    pub fn choose(&mut self, id: String, now: Instant) {
        if self.is_on && self.window.is_none() {
            self.chosen = Some((id.clone(), now));
        }
        self.order(Order::Choose(id));
    }

    /// They want nothing of it any more: "Not now", Esc, or its window is closed.
    pub fn leave(&mut self) {
        match self.window.take() {
            Some(Window::Intro { .. }) => self.order(Order::Mirror(false)),
            Some(Window::Lesson { .. }) => self.order(Order::Leave { keep: false }),
            None => {}
        }
        self.switch_off();
    }

    /// Esc, wherever the keyboard is.
    pub fn escape(&mut self) {
        if self.is_dark() {
            self.leave();
        }
    }

    /// The keyboard has come to the small window. They may have allowed the camera meanwhile.
    pub fn has_keys(&mut self) {
        if self.status.sight == Sight::Refused && matches!(self.window, Some(Window::Intro { .. })) {
            // It would try again by itself, but only after some seconds.
            self.order(Order::Stop);
            self.order(Order::Start);
        }
    }

    // What it hears.

    pub fn hear(&mut self, news: News, around: &Surroundings, now: Instant) {
        self.clicks.screen = size(&main(around));
        match (news, &mut self.window) {
            (News::Status(status), _) => self.know(status, around, now),
            (News::Mirror(picture), Some(Window::Intro { .. })) => self.picture = Some(picture),
            (News::Lesson { page: new, hint: says }, Some(Window::Lesson { page, hint, until, .. })) => {
                (*page, *hint, *until) = (Some(new), says, None);
            }
            (News::OpenEyes, Some(Window::Lesson { .. })) => self.wishes.push(Wish::Chime(Chime::Open)),
            (News::Rests(place), None) if self.is_on => self.clicks.look(place, now),
            (News::Armed, None) if self.is_on => self.clicks.arm(),
            (News::Clicks(place), None) if self.is_on => self.clicks.click(place, now),
            (News::Lost, None) => self.clicks.clear(),
            _ => {}
        }
    }

    pub fn saw(&mut self, id: u64, things: Option<Things>, now: Instant) {
        if self.is_on && self.window.is_none() {
            self.clicks.saw(id, things, now);
        }
    }

    fn know(&mut self, status: Status, around: &Surroundings, now: Instant) {
        if status.turn != self.status.turn {
            // That was the picture of another camera.
            self.picture = None;
        }
        self.status = status;
        // 0.1 is what most people have.
        self.clicks.error = if self.status.knows_here { self.status.error } else { 0.1 };
        if self.decides.is_some() {
            return self.begin(around, now);
        }
        let has_trouble = is_trouble(self.status.sight);
        match self.window {
            Some(Window::Intro { is_for_trouble: true, .. })
                if self.status.knows_here && self.status.sight == Sight::Sees =>
            {
                self.window = None;
                self.order(Order::Mirror(false));
            }
            None if self.is_on => {
                let is_new = |since: Instant| now < since + TROUBLE_SHOWS;
                let used = &self.status.used;
                let is_there =
                    self.chosen.take_if(|(id, _)| Some(&*id) == used.as_ref()).is_some_and(|(_, at)| is_new(at));
                let is_new = self.since.is_some_and(is_new);
                if is_there && !self.status.knows_here {
                    // It does not know their eyes by this one yet.
                    self.open(false, around);
                } else if is_new && has_trouble {
                    self.open(true, around);
                }
            }
            _ => {}
        }
    }

    // Time.

    pub fn next(&self) -> Option<Instant> {
        let lesson = if let Some(Window::Lesson { until, .. }) = self.window { until } else { None };
        [self.decides, lesson, self.clicks.next()].into_iter().flatten().min()
    }

    pub fn wake(&mut self, around: &Surroundings, now: Instant) {
        if self.decides.is_some_and(|until| now >= until) {
            self.begin(around, now);
        }
        if let Some(Window::Lesson { until, is_dead, .. }) = &mut self.window
            && until.take_if(|until| now >= *until).is_some()
        {
            // Nobody may be left in front of a dark screen on which nothing happens.
            *is_dead = true;
        }
        self.clicks.wake(now);
    }

    // The person's hand and keys.

    pub fn pick(&mut self, piece: Piece, spot: Spot, around: &Surroundings, now: Instant) -> Option<Decided> {
        match (piece, spot) {
            (Piece::Choice, Spot::One(number)) => self.clicks.choose(Some(number)),
            (Piece::Choice, _) => self.clicks.choose(None),
            (Piece::Lesson, Spot::Weak | Spot::Strong) => {
                let (weak, strong) = self.buttons();
                let does = if spot == Spot::Strong { strong } else { weak };
                self.follow(does?.1, around, now);
            }
            (Piece::Intro, Spot::Weak) => self.leave(),
            (Piece::Intro, Spot::Strong) => match self.main(around) {
                Main::Start { can: true } => self.start(around, now),
                Main::Settings => return Some(Decided::Settings),
                Main::Start { can: false } | Main::Nothing => {}
            },
            (Piece::Intro, Spot::Cameras) => self.open_list(Some(None)),
            (Piece::Intro, Spot::Back) => self.open_list(None),
            (Piece::Intro, Spot::One(number)) => return self.take(number, now),
            _ => {}
        }
        None
    }

    fn open_list(&mut self, open: Option<Option<usize>>) {
        if let Some(Window::Intro { list, .. }) = &mut self.window {
            *list = open;
        }
    }

    fn take(&mut self, number: usize, now: Instant) -> Option<Decided> {
        self.open_list(None);
        let id = self.status.cameras.get(number)?.id.clone();
        if self.status.used.as_ref() != Some(&id) {
            self.choose(id.clone(), now);
        }
        Some(Decided::Camera(id))
    }

    pub fn key(&mut self, piece: Piece, key: Key, around: &Surroundings, now: Instant) -> Option<Decided> {
        if piece == Piece::Lesson {
            match (key, self.buttons().1) {
                (Key::Escape, _) => self.leave(),
                (Key::Enter, Some((_, does))) => self.follow(does, around, now),
                _ => {}
            }
            return None;
        }
        let (used, last) = (self.used(), self.status.cameras.len().checked_sub(1));
        let Some(Window::Intro { list, .. }) = &mut self.window else { return None };
        match (key, *list) {
            (Key::Escape, Some(_)) => *list = None,
            (Key::Escape, None) => self.leave(),
            (Key::Enter, Some(Some(number))) => return self.take(number, now),
            (Key::Enter, None) => return self.pick(piece, Spot::Strong, around, now),
            (Key::Down | Key::Up, None) if last.is_some() => *list = Some(used),
            (Key::Down, Some(marked)) => *list = Some(marked.map_or(Some(0), |at| Some(at + 1)).min(last)),
            (Key::Up, Some(marked)) => *list = Some(marked.map_or(last, |at| Some(at.saturating_sub(1)))),
            _ => {}
        }
        None
    }

    fn start(&mut self, around: &Surroundings, now: Instant) {
        if matches!(self.window, Some(Window::Intro { .. })) {
            self.order(Order::Mirror(false));
        }
        let (wide, high) = size(&main(around));
        let until = Some(now + LESSON_BEGINS);
        self.window = Some(Window::Lesson { turn: self.status.turn, page: None, hint: None, until, is_dead: false });
        self.order(Order::Teach { aspect: wide / high });
        self.wishes.push(Wish::Keys(Piece::Lesson));
    }

    fn follow(&mut self, does: Does, around: &Surroundings, now: Instant) {
        match does {
            Does::Leave => self.leave(),
            Does::Again => self.start(around, now),
            Does::Use => {
                self.window = None;
                self.since = Some(now);
                self.order(Order::Leave { keep: true });
            }
        }
    }

    /// While the dots are shown: no more pictures come, or from another camera.
    fn has_stopped(&self) -> bool {
        let Some(Window::Lesson { turn, is_dead, .. }) = self.window else { return false };
        is_dead || turn != self.status.turn || self.status.sight == Sight::Off || is_trouble(self.status.sight)
    }

    /// Those on the dark screen: the weak one and the strong one.
    fn buttons(&self) -> (Option<Button>, Option<Button>) {
        let (close, not_now) = (Some(("Close", Does::Leave)), Some(("Not now", Does::Leave)));
        let again = Some(("Once more", Does::Again));
        let Some(Window::Lesson { page, hint, .. }) = &self.window else { return (None, None) };
        match page {
            _ if self.has_stopped() => (None, close),
            Some(lesson::Page::Done { verdict: Verdict::Poor, .. } | lesson::Page::Failed) => (not_now, again),
            Some(lesson::Page::Done { .. }) => (again, Some(("Use it", Does::Use))),
            // It waits, and perhaps for ever.
            Some(lesson::Page::Dot { .. }) if *hint == Some(Hint::Blind) => (close, None),
            _ => (None, None),
        }
    }

    fn main(&self, around: &Surroundings) -> Main {
        match self.status.sight {
            _ if around.is_wayland => Main::Nothing,
            Sight::Unable => Main::Nothing,
            // Linux has no such place.
            Sight::Refused if System::here() != System::Linux => Main::Settings,
            sight => Main::Start { can: sight == Sight::Sees },
        }
    }

    // What is to be seen.

    /// `touch`: what the pointer does to a piece.
    pub fn scene(&self, around: &Surroundings, touch: impl Fn(Piece) -> Touch) -> Vec<Shown> {
        let screen = main(around);
        let (wide, high) = size(&screen);
        let whole = Rect::new(0.0, 0.0, wide, high);
        let shown = |piece, view: View, rect: Rect| {
            let rect = rect.grown(view.margin());
            Shown { piece, view, screen, rect, opacity: 1.0 }
        };
        match &self.window {
            Some(Window::Intro { list, .. }) => {
                let view = View::Intro(Box::new(self.intro(*list, around, touch(Piece::Intro))));
                let ((width, height), room) = (view.size(), screen.room());
                let (x, y) = room.middle();
                let rect = keep(Rect::new(x - width / 2.0, y - height / 2.0, width, height), room);
                vec![shown(Piece::Intro, view, rect)]
            }
            Some(Window::Lesson { page, hint, .. }) => {
                let dot = match page {
                    Some(lesson::Page::Dot { place, filled }) if !self.has_stopped() => Some((*place, *filled)),
                    _ => None,
                };
                let note = hint.zip(dot).map(|(hint, ([x, y], _))| match hint {
                    // Not where the dot is.
                    Hint::Blind => Note::Blind { y: high * if (0.35..0.65).contains(&y) { 0.76 } else { 0.5 } },
                    // Close to the dot, so that their eyes stay near it.
                    Hint::KeepStill => {
                        let beside = if y > 0.85 { -64.0 } else { 64.0 };
                        Note::KeepStill { at: ((x * wide).clamp(260.0, wide - 260.0), y * high + beside) }
                    }
                });
                let page = self.page(note, around);
                let dark = Dark { size: (wide, high), page, touch: touch(Piece::Lesson) };
                let mut scene = vec![shown(Piece::Lesson, View::Dark(Box::new(dark)), whole)];
                if let Some(([x, y], filled)) = dot {
                    let half = Dot::SIDE / 2.0;
                    let rect = Rect::new(x * wide - half, y * high - half, Dot::SIDE, Dot::SIDE);
                    scene.push(shown(Piece::Dot, View::Dot(Dot { filled }), rect));
                }
                scene
            }
            None => {
                let mark =
                    self.clicks.mark().map(|(mark, rect): (Mark, Rect)| shown(Piece::Mark, View::Mark(mark), rect));
                let large = self.clicks.large(touch(Piece::Choice));
                let large = large.map(|large| shown(Piece::Choice, View::Large(Box::new(large)), whole));
                mark.into_iter().chain(large).collect()
            }
        }
    }

    fn intro(&self, list: Option<Option<usize>>, around: &Surroundings, touch: Touch) -> Intro {
        let status = &self.status;
        let has_picture = matches!(status.sight, Sight::Sees | Sight::Blind);
        Intro {
            hint: hint(status, around.is_wayland, System::here()),
            // Without any camera the hint says it.
            loose: loose(status).filter(|_| status.sight != Sight::NoCamera),
            cameras: status.cameras.iter().map(|camera| camera.name.clone()).collect(),
            used: self.used(),
            picture: self.picture.clone().filter(|_| has_picture),
            list,
            main: self.main(around),
            has_several_screens: around.screens.len() > 1,
            touch,
            taste: around.taste,
        }
    }

    fn page(&self, note: Option<Note>, around: &Surroundings) -> Page {
        let (weak, strong) = self.buttons();
        let (weak, strong) = (weak.map(|(name, _)| name), strong.map(|(name, _)| name));
        let words = |title: &str, text: &str| Page::Words { title: title.into(), text: text.into(), weak, strong };
        let Some(Window::Lesson { page, .. }) = &self.window else { return Page::Dots { note: None } };
        if self.has_stopped() {
            let otherwise = "Plug it in again, or choose another one in the menu of the eye.".to_string();
            return words("The camera has stopped", &loose(&self.status).unwrap_or(otherwise));
        }
        match page {
            None => Page::Dots { note: None },
            Some(lesson::Page::Dot { .. }) => Page::Dots { note },
            Some(lesson::Page::CloseEyes) => words("Now close both eyes", "Until you hear a sound."),
            Some(lesson::Page::Done { verdict, error }) => {
                let (title, text) = says(*verdict, &far(*error, around.high));
                words(&title, &text)
            }
            Some(lesson::Page::Failed) => words(
                "I could not learn your eyes",
                "Put a light in front of you, sit closer to the camera, and try once more.",
            ),
        }
    }
}

/// Nothing comes from the camera, and that does not end by waiting a moment.
fn is_trouble(sight: Sight) -> bool {
    matches!(sight, Sight::Refused | Sight::NoCamera | Sight::Silent | Sight::Unable)
}

/// Eye control is for this one.
fn main(around: &Surroundings) -> Screen {
    around.screens.first().copied().unwrap_or(crate::panel::NOWHERE)
}

/// In points.
fn size(screen: &Screen) -> (f64, f64) {
    (screen.whole.width / screen.unit, screen.whole.height / screen.unit)
}

#[cfg(test)]
#[path = "looking_tests.rs"]
mod tests;

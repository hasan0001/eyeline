//! What an app says of a place in one of its windows, for a step that presses by itself what comes there. It is asked on a
//! thread of its own, because an app may take a second to answer, and whoever presses cannot wait for that.

use super::elements::{Elements, role_of};
use super::{Facts, Kind, Point, Rect, Target, allowed, desk, is_container, is_in_front};
use crate::hub::lock;
use crate::input::{ActError, desktop, is_bar, running};
use crate::rank::{Rank, this_thread};
use std::collections::VecDeque;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// How often it is looked whether the window still is where it was and shows the same page.
const LOOKS: Duration = Duration::from_millis(200);
/// So far up from a place its control may be, and so many parts of what lies there are asked for their names.
const HIGH: usize = 16;
const PARTS: usize = 24;
/// So far down a place in a page may lie at most, counted from the window.
const DEEP: usize = 40;
/// What has appeared is known by squares of the screen, so a control may reach out of them by so much.
const EDGE: Point = (24.0, 24.0);
/// The number of a question that is asked once more, for which nobody waits.
const AGAIN: u64 = 0;

/// What an app says of something that has appeared in its window.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lies {
    /// The control that has appeared, and its words or those that have appeared without one. A drawing has neither.
    pub role: Option<&'static str>,
    pub words: Option<String>,
    /// The names of all that has appeared there, and of all that it lies in.
    pub names: Vec<String>,
    pub is_greyed_out: bool,
    /// It lies in a page of the web.
    pub is_page: bool,
    /// The app has said something at all, and all of what it lies in has answered, up to the window.
    pub has_answered: bool,
    pub is_sure: bool,
}

/// Why the window is no longer the one that was meant.
#[derive(Clone, Debug, PartialEq)]
pub enum Changed {
    /// It is closed, or has moved, or another one of the same app lies over it.
    Window,
    /// It shows something else, which is called so.
    Page(String),
}

pub struct Lookout {
    pub target: Target,
    asks: mpsc::Sender<Ask>,
    answers: mpsc::Receiver<(Ask, Answer)>,
    asked: u64,
    /// So many answers are still to come to what was asked once more.
    owed: usize,
    /// Answers for which nobody waited any more, and the places.
    missed: Vec<(Point, Lies)>,
    changed: Arc<Mutex<Option<Changed>>>,
}

/// The number of the question, the place, and what has appeared there.
type Ask = (u64, Point, Rect);
type Answer = Result<Option<Lies>, Changed>;

impl Lookout {
    /// Look out over this part of a window of `app`, or without a name of the app that lies uppermost there. Returns once the app
    /// tells what its page holds, if it shows one, because until then every place would seem to be empty.
    pub fn over(
        elements: &Elements,
        app: Option<&str>,
        area: &Rect,
        go_on: &dyn Fn() -> bool,
    ) -> Result<Lookout, ActError> {
        let refuse = |why: String| ActError::new(409, why);
        desk::may_look().map_err(refuse)?;
        let app = match app {
            Some(name) => running(name)?,
            None => {
                let there = samples(area).filter_map(|(x, y)| desktop::at(x, y).ok()).find(|there| !is_bar(&there.app));
                there.ok_or_else(|| refuse("nobody says which app is there; name it in app".into()))?.app
            }
        };
        let app = allowed(app)?;
        let target = desk::target(&app, Some(area.middle()), desk::kind(&app)).map_err(refuse)?;
        if target.kind == Kind::Canvas {
            let name = &app.name;
            return Err(refuse(format!(
                "{name} does not say what lies in its window, so nothing is pressed there unseen"
            )));
        }
        elements.trees.page(&target, go_on);
        let (asks, asked) = mpsc::channel::<Ask>();
        let (answer, answers) = mpsc::channel();
        let changed = Arc::new(Mutex::new(None));
        let (window, middle, mut title, news) = (target.clone(), area.middle(), title(&target), changed.clone());
        let work = move || {
            this_thread(Rank::Answers);
            let page = page(&window, middle);
            let (mut looked, mut every, mut again) = (Instant::now(), LOOKS, Vec::new());
            loop {
                let time = if again.is_empty() { every.saturating_sub(looked.elapsed()) } else { Duration::ZERO };
                let first = match asked.recv_timeout(time) {
                    Ok(first) => Some(first),
                    Err(RecvTimeoutError::Disconnected) => return,
                    Err(RecvTimeoutError::Timeout) => None,
                };
                let mut newest = None;
                for ask in first.into_iter().chain(asked.try_iter()) {
                    // Whoever has asked anew no longer waits for the answer before.
                    if ask.0 == AGAIN { again.push(ask) } else { newest = Some(ask) }
                }
                if let Some(ask) = newest.or_else(|| again.pop()) {
                    drop(answer.send((ask, lies(&window, ask.1, &ask.2))));
                }
                if looked.elapsed() >= every {
                    looked = Instant::now();
                    *lock(&news) = differs(&window, &mut title, (page.as_deref(), middle));
                    // An app that is slow to answer is asked for half of the time at most.
                    every = LOOKS.max(looked.elapsed() * 2);
                }
            }
        };
        thread::Builder::new().name("lookout".into()).spawn(work).map_err(|e| ActError::new(500, e.to_string()))?;
        Ok(Lookout { target, asks, answers, asked: AGAIN, owed: 0, missed: Vec::new(), changed })
    }

    /// What lies at this place, where this has appeared. Nothing if the app does not say, or not within `time`.
    pub fn lies(&mut self, at: Point, thing: &Rect, time: Duration) -> Answer {
        self.asked += 1;
        let until = Instant::now() + time;
        if self.asks.send((self.asked, at, *thing)).is_err() {
            return Ok(None);
        }
        loop {
            match self.answers.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(((which, ..), answer)) if which == self.asked => return answer,
                Ok(late) => self.keep(late),
                Err(_) => return Ok(None),
            }
        }
    }

    /// Ask once more what lies there, without waiting for it. `late` gives the answer.
    pub fn ask_again(&mut self, at: Point, thing: &Rect) {
        self.owed += usize::from(self.asks.send((AGAIN, at, *thing)).is_ok());
    }

    fn keep(&mut self, ((which, at, _), answer): (Ask, Answer)) {
        self.owed -= usize::from(which == AGAIN);
        self.missed.extend(answer.ok().flatten().map(|lies| (at, lies)));
    }

    /// What the app has said by now of earlier places, after nobody waited for it any more.
    pub fn late(&mut self) -> Vec<(Point, Lies)> {
        while let Ok(late) = self.answers.try_recv() {
            self.keep(late);
        }
        std::mem::take(&mut self.missed)
    }

    /// Whether an answer is still to come to what was asked once more.
    pub fn is_owed(&self) -> bool {
        self.owed > 0
    }

    pub fn changed(&self) -> Option<Changed> {
        lock(&self.changed).clone()
    }

    /// Whether the owner has this very window in front.
    pub fn is_the_owners(&self) -> bool {
        desktop::keyboard_target().is_ok_and(|front| is_in_front(&self.target, &front))
    }
}

/// Nine places, spread over this part of the desktop, the middle first.
pub fn samples(area: &Rect) -> impl Iterator<Item = Point> {
    let part = |i: usize| [0.5, 1.0 / 6.0, 5.0 / 6.0][i];
    let area = *area;
    (0..9).map(move |i| (area.x + area.w * part(i % 3), area.y + area.h * part(i / 3)))
}

fn title(target: &Target) -> Option<String> {
    Some(desk::window_of(target)?.facts().ok()?.label)
}

/// What the page that is seen at this place calls itself. That is the outermost one, since a page can hold others.
fn page(target: &Target, at: Point) -> Option<String> {
    let mut here = Some(target).filter(|target| target.kind.is_web()).and_then(|target| desk::hit(target, at));
    let mut name = None;
    for _ in 0..DEEP {
        let Some(node) = here else { break };
        let Ok(facts) = node.facts() else { break };
        if facts.role == "AXWebArea" {
            name = Some(facts.label);
        }
        here = node.parent();
    }
    name.filter(|name| !name.trim().is_empty())
}

/// Only the letters of a title: "Inbox (3)" is the same page as "Inbox".
fn letters(title: &str) -> String {
    title.chars().filter(|c| c.is_alphabetic()).collect()
}

/// `page` is what the page at this place called itself at the beginning. A browser adds words of its own to the title of the
/// window, such as that the page makes a sound, and takes them away again. So as long as the page keeps its name, another title
/// is no other page.
fn differs(target: &Target, was: &mut Option<String>, page: (Option<&str>, Point)) -> Option<Changed> {
    if desk::window_frame(target.window).is_none_or(|frame| !frame.is_near(&target.frame)) {
        return Some(Changed::Window);
    }
    let now = title(target)?;
    let is_same = |a: &str, b: &str| letters(a) == letters(b);
    if is_same(was.as_ref()?, &now) {
        return None;
    }
    let (page, at) = page;
    if !page.is_some_and(|page| self::page(target, at).is_some_and(|now| is_same(page, &now))) {
        return Some(Changed::Page(now));
    }
    *was = Some(now);
    None
}

fn lies(target: &Target, at: Point, thing: &Rect) -> Answer {
    // The click would go to the one that lies uppermost there.
    if desk::target(&target.app, Some(at), target.kind).map_or(true, |now| now.window != target.window) {
        return Err(Changed::Window);
    }
    let Some(first) = desk::hit(target, at) else { return Ok(None) };
    let around = thing.wider(EDGE);
    let holds = |frame: &Rect| {
        let (right, bottom) = (frame.x + frame.w, frame.y + frame.h);
        let (is_across, is_down) = (right <= around.x + around.w, bottom <= around.y + around.h);
        !frame.is_empty() && frame.x >= around.x && frame.y >= around.y && is_across && is_down
    };
    let (mut found, mut whole, mut next) = (Lies::default(), None, Some(first));
    for level in 0..HIGH {
        let Some(node) = next else { break };
        let Ok(facts) = node.facts() else { break };
        found.has_answered = true;
        if matches!(facts.role.as_str(), "AXWindow" | "AXWebArea" | "AXApplication") {
            (found.is_page, found.is_sure) = (facts.role == "AXWebArea", true);
            break;
        }
        next = node.parent();
        if is_container(&facts.role) {
            continue;
        }
        let words = words(&facts);
        let is_text = facts.role == "AXStaticText";
        // What it lies in is there already, such as the field of a game.
        if holds(&facts.frame) || (level == 0 && is_text) {
            whole = Some(node);
            if let (None, Some(role)) = (found.role, role_of(&facts, "")) {
                (found.role, found.is_greyed_out) = (Some(role), !facts.enabled);
            }
            found.words = found.words.take().or_else(|| words.clone());
        }
        found.names.extend(words);
    }
    if !found.has_answered {
        return Ok(None);
    }
    // The words on a button that is drawn in parts lie beside the place that is pressed.
    let mut open: VecDeque<_> = whole.into_iter().flat_map(|whole| whole.children("")).collect();
    for _ in 0..PARTS {
        let Some(node) = open.pop_front() else { break };
        let Ok(facts) = node.facts() else { continue };
        if let Some(words) = words(&facts) {
            found.words.get_or_insert_with(|| words.clone());
            found.names.push(words);
        }
        open.extend(node.children(&facts.role));
    }
    Ok(Some(found))
}

/// What somebody reads there. What a field holds is not its name.
fn words(facts: &Facts) -> Option<String> {
    let value = facts.value.as_ref().filter(|_| facts.role == "AXStaticText");
    let all = [Some(&facts.label), value];
    all.into_iter().flatten().map(|text| text.trim()).find(|text| !text.is_empty()).map(str::to_string)
}

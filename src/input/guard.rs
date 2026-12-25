//! Keeps steps from going on when they go wrong, whichever AI sends them. Before a step at a place the window has to look
//! as in the last picture that the AI got, and after each step of a row it has to be seen that the step worked.
//!
//! All it goes by are looks at the window, so it holds for a form as for a board, and for an app that tells nothing of
//! itself. Where the system gives no picture of a window, the steps go on unwatched.

use super::tasks::{BAR_SESSION, is_of_the_eye};
use super::{ActError, Do, Place, Step};
#[cfg(not(test))]
use crate::capture;
use crate::hub::{Frame, ScreenGeom, lock};
use crate::quiet::{self, Facts, Kind, Point, Rect, Target};
use crate::scene::{Others, Scene, Strict, is_much, is_tall, leave_out, pieces};
use serde::Deserialize;
use std::collections::VecDeque;
use std::sync::Mutex;
use std::thread::sleep;
use std::time::{Duration, Instant};

/// How many windows an AI is taken to remember, and how many AIs. Each window takes about as much memory as a small icon.
const KEPT: usize = 6;
const AIS: usize = 8;
/// An app draws what was typed with the next picture of the screen. Two looks lie at least so far apart as one of those
/// takes.
const DRAWS: Duration = Duration::from_millis(12);
const LOOK_AGAIN: Duration = Duration::from_millis(8);
/// How long an app may take to show what came of a step. Of a key or a button by its name nothing may show at all, so
/// that is only waited for if something is typed or done at a place after it.
const ANSWERS: Duration = Duration::from_millis(300);
const BRIEFLY: Duration = Duration::from_millis(60);
/// For what the owner is told: the AI would need longer than that to see it.
const TELLS: Duration = Duration::from_millis(800);
/// Some apps judge an entry only after a while. So the first one of a row is watched for this long, and the ones after it
/// for as long as the app took for its last word on the first.
const JUDGES: Duration = Duration::from_millis(450);
/// A page may play for a moment with what it shows, such as a wave over a row that is complete. So before anything is
/// stopped because the window looks different, it gets time to come to rest. It rests when nothing has moved for a while.
/// To ask the AI costs more than the longest of these.
const SETTLES: Duration = Duration::from_millis(1500);
const CALM: Duration = Duration::from_millis(120);
/// Two pictures for an AI this close to each other show whether the window was still moving.
const SOON: Duration = Duration::from_millis(500);
/// A look that is no older than this shows how things are before the next step too.
const FRESH: Duration = Duration::from_millis(50);
/// The picture of a window at its largest, as an AI gets it.
const LARGEST: (f64, f64) = (1280.0, 800.0);
/// How far around the places of a row a change is a reason to stop before it.
const AROUND: (f64, f64) = (300.0, 200.0);
/// What belongs to a place: about a cell of a table, and for a text as much as its letters take.
const CELL: (f64, f64) = (45.0, 20.0);
pub(super) const LETTER: f64 = 9.0;
pub(super) const LONGEST: f64 = 600.0;
/// The line in which a place lies, where a field may light up from end to end.
pub(super) const LINE: f64 = 24.0;
const EVERYWHERE: Rect = Rect { x: -1e6, y: -1e6, w: 2e6, h: 2e6 };
/// More blocks than this are no list that opens at a field.
const LIST: usize = 150;
/// So far beside its middle a field may begin, and with it the list, and so close below it the first letters.
const ASIDE: f64 = 320.0;
const GAP: f64 = 4.0;
const CLOSE: f64 = 24.0;
/// What was seen to change after an entry is forgotten when it stays the same after so many.
const FORGOTTEN: u32 = 5;
/// All is back as it was if of so many blocks that have changed no more than one is not as the AI knows it.
const BACK: usize = 5;
/// These keys go on to the next field or cell. Whatever else opens after them was not asked for.
const GOES_ON: [&str; 3] = ["tab", "left", "right"];

#[cfg(test)]
pub(super) mod tests;

/// How closely the steps of a request are watched.
#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
pub struct Care {
    /// Off: they go on whatever the window shows.
    pub check: bool,
    /// How many steps of the same script went before these.
    pub before: usize,
    /// More of them come after these, so what came of the last one matters too.
    pub more: bool,
    /// The owner is told that it is done as soon as the last one is seen to have worked. Whatever it opens is what they wanted.
    pub tells: bool,
    /// All steps of the request that these are a part of.
    #[serde(skip)]
    pub of: usize,
}

impl Default for Care {
    fn default() -> Care {
        Care { check: true, before: 0, more: false, tells: false, of: 0 }
    }
}

/// What a picture showed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Of {
    Screen,
    Window { number: i64, pid: u32 },
}

/// What an AI knows of a window.
#[derive(Clone)]
pub(super) struct Known {
    whose: String,
    of: Of,
    /// The number of the picture from which it is known, and when that was taken. Zero: there was none.
    picture: u64,
    taken: Instant,
    /// How it looked in that picture, with what the AI's own steps have changed at their places since.
    seen: Scene,
    strict: Strict,
    /// It was seen to look so when the AI came to act there.
    agrees: bool,
    /// How it looked after the last step that went well.
    last: Option<Scene>,
    /// How long this app takes for its last word on an entry.
    judges: Option<Duration>,
}

/// What changes again and again in a window: a chat, a film, sums that are worked out anew. It is learned when it was the
/// reason for a stop, so that nobody is stopped by it a second time.
#[derive(Clone, Default)]
struct Habit {
    whose: String,
    window: i64,
    /// The blocks are counted from the corner of the screen.
    on_screen: bool,
    /// What does so on its own, and what does after an entry.
    alone: Others,
    after: Others,
    /// So many entries have changed nothing there.
    calm: u32,
    /// The picture at which it was learned. It counts from the next one on, when the AI has seen what it is.
    picture: u64,
}

impl Habit {
    /// All that lies between these blocks belongs to it.
    fn learn(all: &mut Others, blocks: Others) {
        all.extend(blocks);
        let (cols, rows): (Vec<_>, Vec<_>) = all.keys().copied().unzip();
        let of = |all: &[i32]| all.iter().min().copied().zip(all.iter().max().copied());
        if let (Some((left, right)), Some((top, bottom))) = (of(&cols), of(&rows)) {
            all.extend((top..=bottom).flat_map(|row| (left..=right).map(move |col| ((col, row), true))));
        }
    }
}

/// What the AIs know, the newest first.
#[derive(Default)]
struct Memory {
    pictures: u64,
    known: VecDeque<Known>,
    habits: VecDeque<Habit>,
}

#[derive(Default)]
pub struct Scenes(Mutex<Memory>);

impl Scenes {
    /// The AI behind this session gets this picture.
    pub fn show(&self, session: &str, of: Of, frame: &Frame) {
        let corner = (frame.screen.x.into(), frame.screen.y.into());
        let Some(seen) = Scene::of(frame, corner) else { return };
        let mut memory = lock(&self.0);
        let was = memory.known.iter().find(|old| (old.whose.as_str(), old.of) == (session, of));
        let moves =
            was.is_some_and(|was| was.taken.elapsed() < SOON && !was.seen.others(&seen, Strict::Same).is_empty());
        let strict = match of {
            Of::Screen => Strict::Screen,
            _ if moves => Strict::Moving,
            _ => Strict::Same,
        };
        memory.pictures += 1;
        let (whose, picture, taken) = (session.into(), memory.pictures, Instant::now());
        memory.put(0, Known { whose, of, picture, taken, seen, strict, agrees: false, last: None, judges: None });
    }

    /// What this AI knows of the window in which something is to be done. Places in the picture of a window are known from
    /// that picture, also when the whole screen was shown since. The eye shows all of its AIs the screen.
    fn find(&self, whose: &str, window: &Target, at: Point, is_named: bool) -> Option<Known> {
        let memory = lock(&self.0);
        let is_own = |known: &&Known| known.whose == whose || (is_of_the_eye(whose) && known.whose == BAR_SESSION);
        let own = || memory.known.iter().filter(is_own);
        let is_it = |known: &&Known| known.is_of(window);
        let shows = |known: &&Known| is_it(known) || (known.of == Of::Screen && known.seen.has(at));
        // A window that has opened over the one in the picture.
        let below = |known: &&Known| match known.of {
            Of::Window { pid, .. } => pid == window.app.pid && known.seen.has(at),
            Of::Screen => false,
        };
        let named = own().find(is_it).filter(|_| is_named);
        let found = named.or_else(|| own().find(shows)).or_else(|| own().find(below)).cloned()?;
        // From a picture of more it is known only for this one window.
        let of = Of::Window { number: window.window, pid: window.app.pid };
        let strict = if found.is_of(window) { found.strict } else { Strict::Screen };
        Some(Known { whose: whose.into(), of, strict, ..found })
    }

    /// What has become of it, unless the AI has got a newer picture meanwhile.
    fn keep(&self, new: Known) {
        let mut memory = lock(&self.0);
        if let Some(at) = memory.known.iter().position(|old| old.picture == new.picture) {
            memory.put(at, new);
        }
    }

    fn habit(&self, known: &Known) -> Habit {
        let found = lock(&self.0).habits.iter().find(|habit| habit.is_of(known)).cloned();
        found.unwrap_or_else(|| Habit {
            whose: known.whose.clone(),
            window: known.number(),
            on_screen: matches!(known.strict, Strict::Screen),
            ..Habit::default()
        })
    }

    fn learn(&self, known: &Known, habit: &Habit) {
        let mut memory = lock(&self.0);
        memory.habits.retain(|old| !old.is_of(known));
        memory.habits.push_front(habit.clone());
        memory.habits.truncate(KEPT * AIS);
    }
}

impl Memory {
    fn put(&mut self, at: usize, new: Known) {
        self.known.retain(|old| (&old.whose, old.of) != (&new.whose, new.of));
        self.known.insert(at.min(self.known.len()), new);
        let mut ais: Vec<(String, usize)> = Vec::new();
        self.known.retain(|known| match ais.iter_mut().find(|(whose, _)| *whose == known.whose) {
            Some((_, windows)) => {
                *windows += 1;
                *windows <= KEPT
            }
            None => {
                ais.push((known.whose.clone(), 1));
                ais.len() <= AIS
            }
        });
    }
}

impl Known {
    fn is_of(&self, window: &Target) -> bool {
        self.number() == window.window
    }

    /// Whether all is again as the AI knows it, although much is different from how it `was` a moment ago. Then that look has
    /// met rows halfway between two colours, where nobody can read them.
    fn is_back(&self, was: &Scene, now: &Scene, by_itself: &Others, lines: &VecDeque<Rect>) -> bool {
        let (_, far) = changed(was, now, by_itself, lines);
        // Another digit in the same place looks much like the one before.
        let strange = self.seen.others(now, Strict::Same);
        let news = far.keys().filter(|block| strange.contains_key(block)).count();
        self.picture > 0 && news * BACK <= far.len() && !changed(&self.seen, now, by_itself, lines).0
    }

    /// Zero for the whole screen.
    fn number(&self) -> i64 {
        if let Of::Window { number, .. } = self.of { number } else { 0 }
    }
}

impl Habit {
    fn is_of(&self, known: &Known) -> bool {
        (self.whose.as_str(), self.window, self.on_screen)
            == (known.whose.as_str(), known.number(), matches!(known.strict, Strict::Screen))
    }
}

/// What is to be seen of one step.
#[derive(Default)]
pub(super) struct Plan {
    /// It is done at this place.
    at: Option<Point>,
    /// Another place that it ends at.
    to: Option<Point>,
    /// Something is typed after this click, so both are one entry. One look after them is enough.
    leads: bool,
    /// It types into the place that was clicked before it.
    follows: bool,
    /// It only waits.
    idles: bool,
    /// It makes an entry, and this text has to appear. Empty if none has to.
    pub types: bool,
    pub text: String,
    /// It finds its control by name or number, wherever that is now.
    finds: bool,
    /// It goes on to the next field or cell.
    goes_on: bool,
    /// It ends with Return.
    sends: bool,
    /// It scrolls, so the window is to change as a whole.
    rolls: bool,
    /// Something comes after it, so it matters whether it worked, and for how long that is waited for.
    waits: Option<Duration>,
}

impl Plan {
    fn all(steps: &[Step], care: &Care) -> Vec<Plan> {
        let mut plans: Vec<Plan> = steps.iter().map(Plan::of).collect();
        let is_part = care.more || care.before > 0;
        let is_entry = |plan: &Plan| plan.at.is_some() || plan.types;
        let is_row = plans.iter().any(is_entry) && plans.iter().filter(|plan| !plan.idles).count() > 1;
        for i in 0..steps.len() {
            let next = (i + 1..steps.len()).find(|next| !plans[*next].idles);
            let types_next = next.filter(|next| {
                matches!(steps[i].what, Do::Click { at: Place::At(_), .. })
                    && matches!(steps[*next].what, Do::Type { into: None, .. } | Do::Key(_))
            });
            if let Some(next) = types_next {
                (plans[i].leads, plans[next].at, plans[next].follows) = (true, plans[i].at, true);
                continue;
            }
            let is_seen = matches!(
                steps[i].what,
                Do::Click { .. } | Do::Drag { .. } | Do::Scroll { .. } | Do::Type { .. } | Do::Key(_)
            );
            if next.is_none() && care.tells && is_seen {
                plans[i].waits = Some(TELLS);
                continue;
            }
            if !is_seen || !(is_row || is_part) || !(next.is_some() || care.more) {
                continue;
            }
            let is_open = is_entry(&plans[i]) || next.map_or(care.more, |next| is_entry(&plans[next]));
            plans[i].waits = Some(if is_open && !plans[i].goes_on { ANSWERS } else { BRIEFLY });
        }
        plans
    }

    pub fn of(step: &Step) -> Plan {
        // Return sends a text or goes on to the next field, and then it may be gone again.
        let shown = |text: &str| if text.contains(['\n', '\r', '\t']) { "" } else { text.trim() }.to_string();
        let place = |at: &Place| if let Place::At(at) = at { Some(*at) } else { None };
        let is_found = |at: &Place| matches!(at, Place::Element(_) | Place::Named { .. });
        match &step.what {
            Do::Click { at, .. } => Plan { at: place(at), finds: is_found(at), ..Plan::default() },
            Do::Drag { from, to, .. } => Plan { at: Some(*from), to: Some(*to), ..Plan::default() },
            Do::Scroll { at, .. } => Plan { at: place(at), rolls: true, ..Plan::default() },
            Do::Type { into, text } => Plan {
                at: into.as_ref().and_then(place),
                sends: text.ends_with(['\n', '\r']),
                finds: into.as_ref().is_some_and(is_found),
                types: true,
                text: shown(text),
                ..Plan::default()
            },
            Do::Key(key) if step.modifiers.is_empty() && key.chars().count() == 1 => {
                Plan { types: true, text: shown(key), ..Plan::default() }
            }
            Do::Key(key) => Plan {
                goes_on: GOES_ON.contains(&key.to_lowercase().as_str()),
                sends: quiet::is_return(key),
                ..Plan::default()
            },
            Do::Wait(_) => Plan { idles: true, ..Plan::default() },
            _ => Plan::default(),
        }
    }

    /// Whether the window may change as a whole after this, because that is what such a step is for: a button by its name, a
    /// shortcut, Return. After an entry it may not, unless nobody knows where a text of several letters went.
    fn may_open(&self, own: Option<&Rect>) -> bool {
        self.rolls || (own.is_none() && !self.goes_on && !(self.types && self.text.chars().count() < 2))
    }
}

/// What the owner's stop, their pause and the end of the client are asked before every look.
type Stop<'a> = &'a dyn Fn() -> Result<(), ActError>;

/// A window in which some of the steps are done.
struct Watched {
    known: Known,
    /// What moved since the picture for the AI, and was no reason to stop.
    restless: Others,
    habit: Habit,
}

/// The steps of one request while they are carried out.
pub struct Row<'a> {
    scenes: &'a Scenes,
    whose: String,
    care: Care,
    plans: Vec<Plan>,
    windows: Vec<Watched>,
    /// The newest look at the window of the step in hand, and when it was taken.
    look: Option<(Target, Scene, Instant)>,
    /// The lines of the last two places. The field that is left changes as well as the one that is entered.
    lines: VecDeque<Rect>,
    /// Something has opened that a step was to open, or still may, or the window was scrolled. The AI has not seen it yet.
    opened: bool,
    rolled: bool,
    /// Nothing was done yet but entries, so what has changed since did so by itself.
    only_types: bool,
}

impl<'a> Row<'a> {
    pub fn new(steps: &[Step], session: &str, care: &Care, scenes: &'a Scenes) -> Row<'a> {
        let mut care = care.clone();
        care.of = care.of.max(care.before + steps.len());
        Row {
            scenes,
            whose: session.into(),
            plans: Plan::all(steps, &care),
            care,
            windows: Vec::new(),
            look: None,
            lines: VecDeque::new(),
            opened: false,
            rolled: false,
            only_types: true,
        }
    }

    /// Before step `i`, which goes to the window that `find` gives. An error if that no longer looks as the AI knows it. It
    /// `is_named` if the step names the window of the picture that it is about.
    pub fn before(
        &mut self,
        i: usize,
        is_named: bool,
        find: impl Fn(Option<Point>) -> Option<Target>,
        stop: Stop,
    ) -> Result<(), ActError> {
        // The step goes to what lies below a window that has just closed.
        if !self.is_before(i, is_named, &find, stop)? {
            self.look = None;
            self.is_before(i, is_named, &find, stop)?;
        }
        Ok(())
    }

    /// False if the window has closed while it was waited for.
    fn is_before(
        &mut self,
        i: usize,
        is_named: bool,
        find: impl Fn(Option<Point>) -> Option<Target>,
        stop: Stop,
    ) -> Result<bool, ActError> {
        let plan = &self.plans[i];
        let is_watched = plan.waits.is_some() || plan.leads || (plan.types && self.care.of > 1);
        if !self.care.check || plan.follows || plan.idles || (plan.at.is_none() && !is_watched) {
            return Ok(true);
        }
        let Some(window) = find(plan.at) else {
            self.look = None;
            return Ok(true);
        };
        let mut known = self.windows.iter().position(|one| one.known.is_of(&window));
        if known.is_none() {
            let at = plan.at.unwrap_or(window.frame.middle());
            if let Some(found) = self.scenes.find(&self.whose, &window, at, is_named) {
                known = Some(self.windows.len());
                self.windows.push(Watched { habit: self.scenes.habit(&found), known: found, restless: Others::new() });
            }
        }
        // Whoever has seen nothing cannot be mistaken about it.
        if known.is_none() && !is_watched {
            return Ok(true);
        }
        let is_fresh = |(of, _, when): &(Target, Scene, Instant)| of.window == window.window && when.elapsed() < FRESH;
        if !self.look.as_ref().is_some_and(is_fresh) {
            stop()?;
            let now = look(&window, known.map(|known| &self.windows[known].known));
            self.look = now.map(|now| (window, now, Instant::now()));
        }
        let Some((window, now, _)) = &self.look else { return Ok(true) };
        let Some(known) = known else {
            let known = Known {
                whose: self.whose.clone(),
                of: Of::Window { number: window.window, pid: window.app.pid },
                picture: 0,
                taken: Instant::now(),
                seen: now.clone(),
                strict: Strict::Same,
                agrees: true,
                last: Some(now.clone()),
                judges: None,
            };
            self.windows.push(Watched { habit: self.scenes.habit(&known), known, restless: Others::new() });
            return Ok(true);
        };
        let Watched { known, restless, habit } = &mut self.windows[known];
        let may_be_red = window.kind != Kind::Canvas;
        // The verdict on the step before may have come only now.
        let came_red = |last: &Scene| {
            may_be_red
                && last.turns_red(now, &known.seen, &EVERYWHERE, None)
                && !changed(last, now, restless, &self.lines).0
        };
        let step = (0..i).rev().find(|i| !self.plans[*i].idles).map_or(self.care.before, |i| self.care.before + i + 1);
        if step > 0 && known.last.as_ref().is_some_and(came_red) {
            return Err(self.stopped("after", step, RED));
        }
        let is_blind = plan.types && !self.opened;
        if (plan.at.is_none() && !is_blind) || (plan.rolls && self.rolled) {
            known.last.get_or_insert_with(|| now.clone());
            return Ok(true);
        }
        let places = self.plans[i..].iter().flat_map(|plan| [plan.at, plan.to]).flatten();
        let places = places.filter(|place| window.frame.has(*place));
        let area = plan.at.map_or(EVERYWHERE, |at| around(at, places));
        let may_blink = |at| quiet::focused(&window.app).is_none_or(|field| is_field_at(&field, at));
        let is_from_screen = matches!(known.strict, Strict::Screen);
        // Whoever names a control means it wherever it is, and without a place nobody knows what is near.
        let is_first = !known.agrees && !plan.finds && (plan.at.is_some() || !is_from_screen);
        let strict = if plan.at.is_some() { known.strict } else { Strict::Moving };
        // It may have changed on its own before the first of these steps, and also between two of them.
        let others = |now: &Scene, by_itself: &Others| {
            let since = known.seen.has_moved(now, &area, strict, by_itself).filter(|_| is_first);
            since.or_else(|| {
                let last = known.last.as_ref()?;
                let moved = last.has_moved(now, &area, Strict::Moving, by_itself)?;
                (!known.is_back(last, now, by_itself, &VecDeque::new())).then_some(moved)
            })
        };
        let mut by_itself = restless.clone();
        if self.only_types && known.picture != habit.picture {
            by_itself.extend(&habit.alone);
        }
        let is_as_known = |now: &Scene| {
            let is_red = may_be_red && is_first && !is_from_screen;
            others(now, &by_itself).is_none()
                && !(is_red && known.seen.turns_red(now, &known.seen, &area, None))
                && !plan.at.is_some_and(|at| known.seen.has_other(now, at, known.strict, || may_blink(at)))
        };
        let Some((now, is_right)) = at_rest(window, known, now.clone(), is_as_known, stop)? else { return Ok(false) };
        if !is_right {
            if self.only_types {
                Habit::learn(&mut habit.alone, others(&now, restless).unwrap_or_default());
                habit.picture = known.picture;
                self.scenes.learn(known, habit);
            }
            return Err(self.stopped("before", self.care.before + i + 1, MOVED));
        }
        if is_first {
            // What was calm since the picture is no chat.
            if touches(&known.seen.others(&now, strict), &habit.alone).is_some_and(|touches| !touches) {
                habit.alone.clear();
                self.scenes.learn(known, habit);
            }
            if !is_from_screen {
                *restless = known.seen.others(&now, Strict::Moving);
            }
            known.agrees = true;
        }
        // Little by little a window may change more than at once, and all of that is known now.
        known.last = Some(now.clone());
        self.look = Some((window.clone(), now, Instant::now()));
        Ok(true)
    }

    /// After step `i`: wait until it shows that it worked. An error if it did not, and true if something was seen to come of it.
    pub fn after(&mut self, i: usize, stop: Stop) -> Result<bool, ActError> {
        let plan = &self.plans[i];
        if plan.idles || plan.leads {
            return Ok(false);
        }
        self.only_types &= plan.types;
        // What such a step opens may also come a while after it.
        let is_opener = plan.at.is_none() && !plan.types && plan.may_open(None);
        self.opened |= is_opener;
        let Some((window, was, _)) = self.look.take() else { return Ok(false) };
        let Some(at) = self.windows.iter().position(|one| one.known.is_of(&window)) else { return Ok(false) };
        let Watched { known, restless, habit } = &mut self.windows[at];
        let own = own_part(plan, &window);
        let own = own.as_ref();
        let Some(patience) = plan.waits else {
            // Nobody looks at what came of it before the AI does.
            if let Some(own) = own {
                known.seen.forget(own);
                known.last.iter_mut().for_each(|last| last.forget(own));
            }
            return Ok(false);
        };
        if let Some(own) = own {
            self.lines.push_front(line_of(own, plan));
            self.lines.truncate(2);
        }
        let mut by_itself = restless.clone();
        if plan.types && known.picture != habit.picture {
            by_itself.extend(&habit.after);
        }
        let lines = &self.lines;
        let changed = |was: &Scene, now: &Scene, by_itself: &Others| changed(was, now, by_itself, lines);
        let typed = own.filter(|_| !plan.text.is_empty());
        // Whoever draws may do so in red.
        let turns_red =
            |now: &Scene| window.kind != Kind::Canvas && was.turns_red(now, &known.seen, &EVERYWHERE, typed);
        let shows = |now: &Scene| {
            was.shows_more(now, typed.unwrap_or(&EVERYWHERE)) || (typed.is_some() && is_held(plan, &window))
        };
        // A Return or a click has to do something besides what was typed. A cursor that blinks and a frame around a field do
        // not count.
        let has_worked = |now: &Scene| {
            let done = if plan.sends { changed(&was, now, &by_itself).1 } else { was.others(now, Strict::Moving) };
            !done.is_empty()
        };
        let is_last = self.plans[i + 1..].iter().all(|plan| plan.idles);
        let is_told = self.care.tells && is_last;
        let least = if plan.types { known.judges.unwrap_or(JUDGES) } else { Duration::ZERO };
        let (began, mut answered, mut before) = (Instant::now(), Duration::ZERO, None::<Scene>);
        sleep(DRAWS);
        let now = loop {
            stop()?;
            let looked = Instant::now();
            let Some(now) = look(&window, Some(known)) else { return Ok(false) };
            // What opens as a whole may well have something red in it.
            if turns_red(&now) && !changed(&was, &now, &by_itself).0 {
                return Err(self.stopped("after", self.care.before + i + 1, RED));
            }
            let rests = before.as_ref().is_some_and(|before| {
                own.is_none_or(|own| before.rests(&now, own)) && changed(before, &now, &by_itself).1.is_empty()
            });
            if !rests {
                answered = began.elapsed();
            }
            // The look has to show how it was then, however long it took.
            let time = looked - began;
            let is_enough = if is_told { has_worked(&now) } else { shows(&now) };
            if time >= patience.max(least) || (time >= least && rests && is_enough) {
                break now;
            }
            before = Some(now);
            sleep(LOOK_AGAIN.saturating_sub(looked.elapsed()));
        };
        let may_open = plan.may_open(own) || is_told;
        let is_near = |now: &Scene| {
            let (much, beyond) = changed(&was, now, &by_itself);
            let is_list = || own.is_some_and(|own| is_a_list(&beyond, &was, now, own));
            !much || may_open || known.is_back(&was, now, &by_itself, lines) || is_list()
        };
        let Some((now, is_right)) = at_rest(&window, known, now, is_near, stop)? else { return Ok(false) };
        let trouble = if !is_right {
            Some(BEYOND)
        } else if own.is_some() && !plan.rolls && turns_red(&now) {
            // An error under a field moves what is below it.
            Some(RED)
        } else {
            typed.filter(|_| !shows(&now)).map(|_| MISSING)
        };
        if let Some(trouble) = trouble {
            if trouble == BEYOND && plan.types {
                Habit::learn(&mut habit.after, changed(&was, &now, restless).1);
                (habit.picture, habit.calm) = (known.picture, 0);
                self.scenes.learn(known, habit);
            }
            return Err(self.stopped("after", self.care.before + i + 1, trouble));
        }
        if plan.types {
            known.judges.get_or_insert(answered.min(JUDGES));
            if let Some(touches) = touches(&was.others(&now, Strict::Moving), &habit.after) {
                habit.calm = if touches { 0 } else { habit.calm + 1 };
                if habit.calm >= FORGOTTEN {
                    habit.after.clear();
                }
                self.scenes.learn(known, habit);
            }
        }
        match own {
            Some(own) => known.seen.learn(&now, own),
            None => known.seen.learn_red(&now),
        }
        let has_worked = has_worked(&now);
        // What has opened stays unknown to the AI, so nothing is done at a place before it has seen it.
        let last = known.last.get_or_insert(was);
        let (has_opened, _) = changed(last, &now, &by_itself);
        if !has_opened {
            *last = now.clone();
        }
        self.opened = has_opened || is_opener;
        self.rolled = has_opened && plan.rolls;
        self.look = Some((window, now, Instant::now()));
        Ok(has_worked)
    }

    /// The step in hand waited for the owner's hands, and nothing of it went out. It is looked at anew.
    pub fn again(&mut self) {
        self.look = None;
    }

    /// The steps are over. What they changed is known when the next ones come without a new picture.
    pub fn end(self) {
        let known = self.windows.into_iter().map(|one| one.known);
        known.filter(|known| known.picture > 0).for_each(|known| self.scenes.keep(known));
    }

    /// Before or after so many steps, counted from the first one of the request or the script.
    fn stopped(&self, when: &str, step: usize, why: &str) -> ActError {
        ActError { look: true, ..ActError::new(409, format!("STOPPED {when} step {step} of {}: {why}", self.care.of)) }
    }
}

const MOVED: &str = "the window no longer looks as in your last picture, so something opened, loaded or moved. Nothing was \
                     done there. This is how it looks now: work it out again from this picture.";
const MISSING: &str = "nothing appeared where that was typed. This is how it looks now.";
const RED: &str = "something red appeared, which usually means that this was wrong. Put it right before you go on. This is \
                   how it looks now.";
const BEYOND: &str =
    "the window changed far beyond that step, such as a message that opened. This is how it looks now.";

/// Look again and again until the window looks right, or until it has come to rest and does not. Nothing if it has closed
/// meanwhile.
fn at_rest(
    window: &Target,
    known: &Known,
    mut now: Scene,
    is_right: impl Fn(&Scene) -> bool,
    stop: Stop,
) -> Result<Option<(Scene, bool)>, ActError> {
    let (began, mut since, mut same) = (Instant::now(), Instant::now(), 0);
    loop {
        if is_right(&now) {
            return Ok(Some((now, true)));
        }
        if (same > 1 && since.elapsed() >= CALM) || began.elapsed() >= SETTLES {
            return Ok(Some((now, false)));
        }
        stop()?;
        sleep(DRAWS);
        let Some(next) = look(window, Some(known)) else { return Ok(None) };
        same += 1;
        if !now.rests(&next, &EVERYWHERE) {
            (since, same) = (Instant::now(), 0);
        }
        now = next;
    }
}

/// How this window looks now, in a picture like the one from which it is known.
pub(super) fn look(window: &Target, known: Option<&Known>) -> Option<Scene> {
    let frame = quiet::window_frame(window.window).unwrap_or(window.frame);
    if frame.is_empty() {
        return None;
    }
    let corner = (f64::from(frame.x as i32), f64::from(frame.y as i32));
    let fits = (LARGEST.0 / frame.w).min(LARGEST.1 / frame.h).min(1.0);
    let (scale, corner) = known.map_or(((fits, fits), corner), |known| match known.strict {
        // Places on the screen stay where they are when the window moves.
        Strict::Screen => (known.seen.scale, known.seen.corner),
        _ => (known.seen.scale, corner),
    });
    let place = ScreenGeom {
        x: frame.x as i32,
        y: frame.y as i32,
        width: frame.w.round() as u32,
        height: frame.h.round() as u32,
    };
    let sized = |points: u32, scale: f64| (f64::from(points) * scale).round().max(1.0) as u32;
    let picture = picture(window.window, place, (sized(place.width, scale.0), sized(place.height, scale.1)));
    Scene::of(&picture.ok()?, corner)
}

#[cfg(not(test))]
use capture::window as picture;
#[cfg(test)]
use quiet::desk::picture;

/// Where the steps of a row go, and what lies around.
fn around(at: Point, places: impl Iterator<Item = Point>) -> Rect {
    let (mut low, mut high) = (at, at);
    for (x, y) in places {
        (low, high) = ((low.0.min(x), low.1.min(y)), (high.0.max(x), high.1.max(y)));
    }
    let (w, h) = (high.0 - low.0 + 2.0 * AROUND.0, high.1 - low.1 + 2.0 * AROUND.1);
    Rect { x: low.0 - AROUND.0, y: low.1 - AROUND.1, w, h }
}

/// Where the change that a step makes is to be expected: around its place, and in the field that has the keyboard if the
/// place lies in it. An app that does not say what has its keyboard may write anywhere in that line. Without a place it is
/// the field that a text went into, if the app tells of one.
pub(super) fn own_part(plan: &Plan, window: &Target) -> Option<Rect> {
    let field = || quiet::focused(&window.app);
    let Some((x, y)) = plan.at else {
        return field().filter(|field| plan.types && field.is_text()).map(|field| field.frame);
    };
    let cell = |(x, y): Point| Rect { x, y, w: 0.0, h: 0.0 }.wider(CELL);
    let own = cell((x, y)).and(&cell(plan.to.unwrap_or((x, y))));
    if plan.text.is_empty() {
        return Some(own);
    }
    let text = (plan.text.chars().count() as f64 * LETTER).min(LONGEST);
    let own = Rect { w: own.w + text, ..own };
    Some(match field() {
        None => own.and(&Rect { x: x - LONGEST, w: 2.0 * LONGEST, ..own }),
        Some(field) if is_field_at(&field, (x, y)) => own.and(&field.frame),
        Some(_) => own,
    })
}

fn is_field_at(field: &Facts, at: Point) -> bool {
    field.is_text() && field.frame.wider(CELL).has(at)
}

/// Whether the field that was typed into says that it holds the text. A window that is covered may not be drawn anew at once.
fn is_held(plan: &Plan, window: &Target) -> bool {
    let holds = |field: &Facts| field.value.as_ref().is_some_and(|value| value.contains(&plan.text));
    let is_it = |field: &Facts| field.is_box() || plan.at.map_or(field.is_text(), |at| is_field_at(field, at));
    quiet::focused(&window.app).is_some_and(|field| is_it(&field) && holds(&field))
}

/// The whole line of a place. A drag leaves its trace only where it went.
pub(super) fn line_of(own: &Rect, plan: &Plan) -> Rect {
    if plan.to.is_some() {
        return *own;
    }
    let line = plan.at.map_or(*own, |(_, y)| Rect { y: y - LINE, h: 2.0 * LINE, ..*own });
    Rect { x: EVERYWHERE.x, w: EVERYWHERE.w, ..own.and(&line) }
}

/// Whether some of these blocks belong to what is known to change, if anything is.
fn touches(others: &Others, known: &Others) -> Option<bool> {
    (!known.is_empty()).then(|| others.keys().any(|block| known.contains_key(block)))
}

/// Whether much has changed beyond the lines of the last places, and what has. A message may lie on these lines too.
fn changed(was: &Scene, now: &Scene, by_itself: &Others, lines: &VecDeque<Rect>) -> (bool, Others) {
    let mut others = was.others(now, Strict::Moving);
    leave_out(&mut others, by_itself);
    let is_tall = is_tall(&others);
    let lines: Vec<_> = lines.iter().map(|line| now.blocks(line)).collect();
    others.retain(|(col, row), _| !lines.iter().any(|(cols, rows)| cols.contains(col) && rows.contains(row)));
    (is_tall || is_much(&others), others)
}

/// Whether what has opened hangs on the place of the step, below it or above it, such as the suggestions under a field or the
/// menu of a button. Whoever goes on with a key means that. Whoever goes on at another place has not seen it yet, and is
/// stopped before that.
fn is_a_list(others: &Others, was: &Scene, now: &Scene, own: &Rect) -> bool {
    let (opened, rest): (Vec<_>, Vec<_>) = pieces(others).into_iter().partition(is_much);
    let [list] = &opened[..] else { return false };
    let (_, rows) = now.blocks(own);
    // It begins right there. A message leaves some room, or lies on the place itself.
    let begins = |y: f64| was.shows_letters(now, &Rect { x: own.x - ASIDE, y, w: own.w + 2.0 * ASIDE, h: CLOSE });
    let is_below = list.keys().all(|(_, row)| *row >= rows.end) && begins(own.y + own.h + GAP);
    let is_above = list.keys().all(|(_, row)| *row < rows.start) && begins(own.y - GAP - CLOSE);
    list.len() <= LIST && (is_below || is_above) && !is_much(&rest.into_iter().flatten().collect())
}

//! Joins the camera, the face, the lesson and the fit. It has a thread of its own and never makes anybody wait.

use crate::camera::{Camera, Cameras, Open, Trouble};
use crate::face::Finder;
use crate::fit::Fit;
use crate::lesson::{Hint, Lesson, Page};
use crate::present::Present;
use crate::reading::Reading;
use crate::steady::{self, Blink, Steady};
use crate::{Picture, Place};
use parts::Tell;
use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq)]
pub enum Order {
    /// The camera goes on, and stays on until `Stop`, also while there is none: it is used as soon as one is plugged in.
    Start,
    Stop,
    /// Look which cameras there are, also while it is off. `News::Status` tells.
    Look,
    /// Use the camera with this id. While it is not there, another one is used.
    Choose(String),
    /// Begin the lesson on a screen that is so many heights wide. The camera has to be on.
    Teach {
        aspect: f64,
    },
    /// Leave the lesson. `keep`: use what it has learnt.
    Leave {
        keep: bool,
    },
    /// Delete all that is known of their eyes.
    Forget,
    /// They have looked at `real` when it took them to look at `guess`. `trust`: 0 to 1.
    Correct {
        guess: Place,
        real: Place,
        trust: f64,
    },
    /// Somebody wants to see the picture of the camera, or no longer.
    Mirror(bool),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sight {
    #[default]
    Off,
    Starting,
    Sees,
    /// The camera is on, but there are no eyes in its picture.
    Blind,
    /// The system does not let programs use the camera.
    Refused,
    /// There is none. As soon as one is plugged in, it goes on by itself.
    NoCamera,
    /// There is one, but no picture comes from it. Another program may hold it.
    Silent,
    /// The face model or the library that runs it is missing: this Eyeline cannot do it.
    Unable,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub sight: Sight,
    /// From `Start` to `Stop`, also while there is no camera.
    pub is_on: bool,
    pub cameras: Vec<Camera>,
    /// The id of the camera that is used, or would be.
    pub used: Option<String>,
    /// The name of a camera that comes and goes. That is its cable, or a hub that gives it too little power.
    pub loose: Option<String>,
    /// It knows their eyes by any camera, and by the one that is used.
    pub knows: bool,
    pub knows_here: bool,
    /// How far beside it usually is by this camera, in heights of the screen.
    pub error: f64,
    /// Each time that a camera is opened it is another number. A lesson by another camera is worth nothing.
    pub turn: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum News {
    /// Something of it has changed.
    Status(Status),
    /// What the camera sees, as in a mirror and small (320 pixels wide), up to 15 times a second. Only while somebody wants it.
    Mirror(Arc<Picture>),
    /// Their eyes rest on a place or go to another one, never beyond the screen. Comes with every picture, not in the lesson.
    Rests(Place),
    /// It is not known any more where they look.
    Lost,
    /// Both eyes have been closed for long enough. It counts when they open.
    Armed,
    /// They meant to click, at the place where they looked before they closed their eyes.
    Clicks(Place),
    /// The lesson goes on.
    Lesson { page: Page, hint: Option<Hint> },
    /// They should open their eyes now. It comes again each second until they do: a sound for them.
    OpenEyes,
}

/// Finds the eyes in a picture that was taken at this time.
type See = Box<dyn FnMut(&Picture, f64) -> Option<Reading> + Send>;
/// Gets ready to see. None: this computer cannot.
type Ready = Box<dyn Fn() -> Option<See> + Send>;

/// So often it looks which cameras there are, and whether pictures still come.
const LOOKS: Duration = Duration::from_millis(500);
/// A camera that is there shows something by then.
const PATIENCE: Duration = Duration::from_secs(5);
/// One that has shown something and then stops for so long has been pulled out, or has lost its connection. A computer that is
/// busy with something else can take a second for a picture.
const STOPS: Duration = Duration::from_secs(2);
/// A camera whose pictures have ended so often within so many seconds is not to be trusted for as long, while there is another.
/// It can fail so quickly that the system lists it all the time.
const FAILS: usize = 3;
const FORGIVES: f64 = 30.0;
/// A single picture without a face is nothing.
const BLINDS: f64 = 0.4;
/// What is learnt with each click is written down when nothing new has come for so long.
const SAVES: Duration = Duration::from_secs(1);
/// Some cameras give 60 pictures a second. Half of them are enough, and cost half as much.
const EACH: Duration = Duration::from_millis(25);
const MIRROR_WIDTH: usize = 320;
const MIRROR_EACH: Duration = Duration::from_millis(66);

/// Follows the eyes. When it is dropped, the camera goes off.
pub struct Gaze {
    line: Sender<Comes>,
    thread: Option<std::thread::JoinHandle<()>>,
}

enum Comes {
    Order(Order),
    /// What a picture has shown, of the camera that was opened as number `turn`.
    Seen {
        turn: u64,
        reading: Option<Reading>,
        time: f64,
        mirror: Option<Picture>,
    },
    End,
}

impl Gaze {
    /// `library` is that of ONNX Runtime, and `models` holds the face model. `kept` is the file for what is learnt of the
    /// person's eyes: numbers. `chosen`: the id of the camera that they have chosen before.
    pub fn new(library: &Path, models: &Path, kept: &Path, chosen: Option<String>, tell: Tell<News>) -> Gaze {
        let (library, models) = (library.to_owned(), models.to_owned());
        let ready = move || {
            let mut finder = Finder::open(&library, &models).ok()?;
            Some(Box::new(move |picture: &Picture, time| finder.read(picture, time)) as See)
        };
        Gaze::with(Box::new(crate::camera::here), Box::new(ready), kept.to_owned(), chosen, tell)
    }

    fn with(
        cameras: Box<dyn FnOnce() -> Box<dyn Cameras> + Send>,
        ready: Ready,
        kept: PathBuf,
        chosen: Option<String>,
        tell: Tell<News>,
    ) -> Gaze {
        let (line, comes) = channel();
        let back = line.clone();
        let work = move || Room::new(cameras(), ready, kept, chosen, tell, back).run(&comes);
        let thread = std::thread::Builder::new().name("gaze".into()).spawn(work).ok();
        Gaze { line, thread }
    }

    /// It is done soon. This waits for nothing.
    pub fn order(&self, order: Order) {
        let _ = self.line.send(Comes::Order(order));
    }
}

impl Drop for Gaze {
    fn drop(&mut self) {
        let _ = self.line.send(Comes::End);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Room {
    cameras: Box<dyn Cameras>,
    ready: Ready,
    kept: PathBuf,
    tell: Tell<News>,
    line: Sender<Comes>,
    status: Status,
    /// What was told last.
    told: Option<Status>,
    present: Present,
    chosen: Option<String>,
    /// Shared with the thread of the camera. Only there while it is on.
    see: Arc<Mutex<Option<See>>>,
    open: Option<Box<dyn Open>>,
    opened: Instant,
    last_picture: Option<Instant>,
    /// Whose pictures have ended, and when: the id of the camera and the time.
    ended: Vec<(String, f64)>,
    /// By the id of the camera. Each one stands elsewhere and sees their eyes differently.
    fits: BTreeMap<String, Fit>,
    changed: Option<Instant>,
    lesson: Option<Lesson>,
    page: Option<(Page, Option<Hint>)>,
    steady: Steady,
    blink: Option<Blink>,
    /// Where they looked in the last two seconds.
    lately: VecDeque<(f64, Place)>,
    shut_since: Option<f64>,
    last_seen: f64,
    is_lost: bool,
    wants_mirror: Arc<AtomicBool>,
    began: Instant,
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Room {
    fn new(
        cameras: Box<dyn Cameras>,
        ready: Ready,
        kept: PathBuf,
        chosen: Option<String>,
        tell: Tell<News>,
        line: Sender<Comes>,
    ) -> Room {
        let fits = std::fs::read(&kept).ok().and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default();
        let mut room = Room {
            cameras,
            ready,
            kept,
            tell,
            line,
            status: Status::default(),
            told: None,
            present: Present::default(),
            chosen,
            see: Arc::default(),
            open: None,
            opened: Instant::now(),
            last_picture: None,
            ended: Vec::new(),
            fits,
            changed: None,
            lesson: None,
            page: None,
            steady: Steady::default(),
            blink: None,
            lately: VecDeque::new(),
            shut_since: None,
            last_seen: 0.0,
            is_lost: true,
            wants_mirror: Arc::default(),
            began: Instant::now(),
        };
        room.status.knows = !room.fits.is_empty();
        room.say();
        room
    }

    fn run(mut self, comes: &Receiver<Comes>) {
        let mut next = Instant::now();
        loop {
            // While it is off, nobody has to look after anything.
            let wait = if self.status.is_on || self.changed.is_some() {
                next.saturating_duration_since(Instant::now())
            } else {
                Duration::from_secs(3600)
            };
            match comes.recv_timeout(wait) {
                Ok(Comes::Order(order)) => self.obey(order),
                Ok(Comes::Seen { turn, reading, time, mirror }) if turn == self.status.turn && self.open.is_some() => {
                    if let Some(mirror) = mirror {
                        (self.tell)(News::Mirror(Arc::new(mirror)));
                    }
                    self.last_picture = Some(Instant::now());
                    self.see(reading, time);
                }
                Ok(Comes::Seen { .. }) | Err(RecvTimeoutError::Timeout) => {}
                Ok(Comes::End) | Err(RecvTimeoutError::Disconnected) => break,
            }
            if Instant::now() >= next {
                next = Instant::now() + LOOKS;
                self.look_after();
            }
            self.say();
        }
        self.open = None;
        self.save();
    }

    fn now(&self) -> f64 {
        self.began.elapsed().as_secs_f64()
    }

    fn say(&mut self) {
        if self.told.as_ref() != Some(&self.status) {
            self.told = Some(self.status.clone());
            (self.tell)(News::Status(self.status.clone()));
        }
    }

    fn obey(&mut self, order: Order) {
        match order {
            Order::Start if !self.status.is_on => {
                self.status.is_on = true;
                self.status.sight = Sight::Starting;
                self.say();
                *lock(&self.see) = (self.ready)();
                self.look(None);
                self.begin();
            }
            Order::Start => {}
            Order::Stop => {
                self.open = None;
                *lock(&self.see) = None;
                (self.status.is_on, self.status.sight) = (false, Sight::Off);
                (self.lesson, self.page) = (None, None);
                self.lose();
            }
            Order::Look => self.look(None),
            Order::Choose(id) => {
                // They want it, so it gets another chance at once.
                self.ended.retain(|(one, _)| *one != id);
                self.chosen = Some(id);
                self.settle();
            }
            Order::Teach { aspect } if self.open.is_some() => {
                (self.lesson, self.page) = (Some(Lesson::new(aspect)), None);
                self.lose();
            }
            Order::Teach { .. } => {}
            Order::Leave { keep } => {
                let learnt = self.lesson.take().and_then(|lesson| lesson.fit().cloned()).filter(|_| keep);
                self.page = None;
                if let (Some(fit), Some(used)) = (learnt, self.status.used.clone()) {
                    self.fits.insert(used, fit);
                    self.changed = Some(Instant::now());
                }
                self.know();
            }
            Order::Forget => {
                self.fits.clear();
                self.changed = None;
                let _ = std::fs::remove_file(&self.kept);
                self.know();
                self.lose();
            }
            Order::Correct { guess, real, trust } => {
                if let Some(fit) = self.status.used.as_ref().and_then(|used| self.fits.get_mut(used)) {
                    fit.correct(guess, real, trust);
                    self.changed = Some(Instant::now());
                }
            }
            Order::Mirror(on) => self.wants_mirror.store(on, SeqCst),
        }
    }

    /// Everything that depends on whose eyes are known by this camera.
    fn know(&mut self) {
        let fit = self.status.used.as_ref().and_then(|used| self.fits.get(used));
        self.blink = fit.map(|fit| Blink::new(fit.open, fit.closed));
        self.status.knows = !self.fits.is_empty();
        self.status.knows_here = fit.is_some();
        self.status.error = fit.map_or(0.0, |fit| fit.error);
    }

    // --- Which camera ---

    /// `gone`: the one that has just been lost, also when it is back already.
    fn look(&mut self, gone: Option<&str>) {
        let all = self.cameras.list();
        self.present.see(&all, gone, self.now());
        self.settle();
    }

    fn settle(&mut self) {
        let now = self.now();
        let steady = self.present.steady(now);
        self.ended.retain(|(_, time)| now - time < FORGIVES);
        let fails = |one: &Camera| self.ended.iter().filter(|(id, _)| *id == one.id).count() >= FAILS;
        let failing = steady.iter().find(|one| fails(one)).map(|one| one.name.clone());
        self.status.loose = self.present.loose(now).or(failing);
        // One that comes and goes only counts when there is no other, or the picture would jump between the two.
        let holds = |one: &&Camera| self.status.loose.as_ref() != Some(&one.name);
        let chosen = steady.iter().filter(holds).find(|one| Some(&one.id) == self.chosen.as_ref());
        // A real one shows a person. What a program shows is anybody's guess, but better than nothing.
        let real = || steady.iter().filter(holds).find(|one| !one.is_virtual);
        let best = chosen.or_else(real).or_else(|| steady.iter().find(holds)).or_else(|| steady.first());
        let best = best.map(|one| one.id.clone());
        self.status.cameras = steady;
        if best != self.status.used {
            self.status.used = best;
            self.know();
            if self.status.is_on {
                self.begin();
            }
        }
    }

    /// Opens the camera that is to be used.
    fn begin(&mut self) {
        self.open = None;
        self.status.turn += 1;
        self.lose();
        (self.opened, self.last_picture) = (Instant::now(), None);
        if lock(&self.see).is_none() {
            self.status.sight = Sight::Unable;
            return;
        }
        let Some(used) = self.status.used.clone() else {
            self.status.sight = Sight::NoCamera;
            return;
        };
        self.status.sight = Sight::Starting;
        let (turn, began, line) = (self.status.turn, self.began, self.line.clone());
        let (see, wants_mirror) = (self.see.clone(), self.wants_mirror.clone());
        let (mut mirrored, mut last): (Option<Instant>, Option<Instant>) = (None, None);
        let each = move |picture: Picture| {
            if last.is_some_and(|last| last.elapsed() < EACH) {
                return;
            }
            last = Some(Instant::now());
            let time = began.elapsed().as_secs_f64();
            let reading = lock(&see).as_mut().and_then(|see| see(&picture, time));
            let is_due = mirrored.is_none_or(|last| last.elapsed() >= MIRROR_EACH);
            let mirror = (wants_mirror.load(SeqCst) && is_due).then(|| small(&picture));
            if mirror.is_some() {
                mirrored = Some(Instant::now());
            }
            let _ = line.send(Comes::Seen { turn, reading, time, mirror });
        };
        match self.cameras.open(&used, Box::new(each)) {
            Ok(open) => self.open = Some(open),
            Err(Trouble::Refused) => self.status.sight = Sight::Refused,
            Err(Trouble::Missing) => self.status.sight = Sight::Silent,
        }
    }

    fn look_after(&mut self) {
        if self.changed.is_some_and(|at| at.elapsed() >= SAVES) {
            self.save();
        }
        if !self.status.is_on || self.status.sight == Sight::Unable {
            return;
        }
        let used = self.status.used.clone();
        match self.last_picture {
            // It has shown something and stopped. Its connection is lost, also when the system still lists it.
            Some(last) if last.elapsed() > STOPS => {
                self.open = None;
                self.last_picture = None;
                self.ended.extend(used.clone().map(|used| (used, self.now())));
                self.look(used.as_deref());
            }
            None if self.opened.elapsed() > PATIENCE => {
                // The person must not sit in front of a window in which nothing happens. It tries again meanwhile.
                self.look(None);
                if used == self.status.used && used.is_some() {
                    let sight = self.status.sight;
                    self.begin();
                    if self.status.sight == Sight::Starting {
                        self.status.sight = if sight == Sight::Starting { Sight::Silent } else { sight };
                    }
                }
            }
            _ => self.look(None),
        }
    }

    // --- What it sees ---

    fn see(&mut self, reading: Option<Reading>, time: f64) {
        if let Some(lesson) = &mut self.lesson {
            lesson.see(reading.as_ref(), time);
            if lesson.wants_open_eyes(time) {
                (self.tell)(News::OpenEyes);
            }
            let page = (lesson.page(), lesson.hint());
            if self.page != Some(page) {
                self.page = Some(page);
                (self.tell)(News::Lesson { page: page.0, hint: page.1 });
            }
        }
        let Some(reading) = reading else {
            if time - self.last_seen > BLINDS {
                self.status.sight = Sight::Blind;
                self.lose();
            }
            return;
        };
        (self.status.sight, self.last_seen) = (Sight::Sees, time);
        if self.lesson.is_some() {
            return;
        }
        let Some(fit) = self.status.used.as_ref().and_then(|used| self.fits.get(used)) else { return };
        let Some(blink) = &mut self.blink else { return };
        let was_shut = blink.is_shut();
        let told = blink.see(reading.open(), time);
        let is_shut = blink.is_shut();
        if is_shut && !was_shut {
            self.shut_since = Some(time);
        }
        match told {
            Some(steady::News::Armed) => (self.tell)(News::Armed),
            Some(steady::News::Click) => {
                if let Some(meant) = self.before(self.shut_since.unwrap_or(time)) {
                    (self.tell)(News::Clicks(meant));
                }
            }
            None => {}
        }
        // While the lids come down and go up, the eyes seem to look elsewhere.
        if is_shut || was_shut {
            return;
        }
        let place = self.steady.see(fit.place(&reading), time).map(|side| side.clamp(0.0, 1.0));
        self.lately.retain(|(at, _)| time - at < 2.0);
        self.lately.push_back((time, place));
        self.is_lost = false;
        (self.tell)(News::Rests(place));
    }

    /// Where they looked shortly before this time.
    fn before(&self, time: f64) -> Option<Place> {
        let then = self.lately.iter().filter(|(at, _)| (0.1..=0.5).contains(&(time - at)));
        let then: Vec<Place> = then.map(|(_, place)| *place).collect();
        if then.is_empty() {
            return self.lately.back().map(|(_, place)| *place);
        }
        Some([0, 1].map(|side| {
            let mut all: Vec<f64> = then.iter().map(|place| place[side]).collect();
            all.sort_by(f64::total_cmp);
            all[all.len() / 2]
        }))
    }

    fn lose(&mut self) {
        self.steady.forget();
        if let Some(blink) = &mut self.blink {
            blink.forget();
        }
        self.lately.clear();
        self.shut_since = None;
        if !std::mem::replace(&mut self.is_lost, true) {
            (self.tell)(News::Lost);
        }
    }

    fn save(&mut self) {
        if self.changed.take().is_none() {
            return;
        }
        let Ok(text) = serde_json::to_vec(&self.fits) else { return };
        // Nobody finds half a file.
        let new = self.kept.with_extension(format!("{}.new", std::process::id()));
        if std::fs::write(&new, text).and_then(|()| std::fs::rename(&new, &self.kept)).is_err() {
            let _ = std::fs::remove_file(new);
        }
    }
}

/// As in a mirror, and small.
fn small(picture: &Picture) -> Picture {
    let width = MIRROR_WIDTH.min(picture.width);
    let height = (picture.height * width / picture.width.max(1)).max(1);
    let mut rgb = Vec::with_capacity(3 * width * height);
    for row in 0..height {
        let from = row * picture.height / height * picture.width;
        for column in 0..width {
            let at = 3 * (from + picture.width - 1 - column * picture.width / width);
            rgb.extend_from_slice(&picture.rgb[at..at + 3]);
        }
    }
    Picture { width, height, rgb }
}

#[cfg(test)]
mod tests;

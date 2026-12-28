//! The thread that carries out what AIs ask for, and the only one that touches the real mouse and keyboard.

use super::driver::Driver;
use super::guard::Row;
use super::pause::Pause;
use super::tasks::{Claims, NO_MOUSE};
use super::{AT_WORK, PATIENCE, STILL};
use super::{
    ActError, Asker, BAR, Button, By, Care, Did, Do, How, Job, KEYS_SETTLE, Mode, Modifier, Outcome, PIECE_UNITS,
    Place, STOPPED, Shared, Step, Task, WAIT_CHECK, Which, desktop, fail, is_bar, running,
};
use crate::apps::{App, BUTTONS, Hit, KEYS};
use crate::files;
use crate::hand::{Called, Deed, Doing};
use crate::orders::record::Seen;
use crate::quiet::{self, About, No, Point, Quiet, Stops};
use crate::rank::{Rank, this_thread};
use crate::settings::Store;
use std::cell::Cell;
use std::sync::atomic::Ordering::SeqCst;
use std::sync::{Arc, mpsc};
use std::thread::{self, sleep};
use std::time::{Duration, Instant};

/// The cursor may sit this far (pixels) from where the agent left it before we call it a human move.
const TAKEOVER_PX: i32 = 4;
/// How long the system may take to count a press. On macOS it took up to 450 ms.
const COUNTED: Duration = Duration::from_millis(1000);
/// How often to look whether the owner's hands are still.
const LOOK_AGAIN: Duration = Duration::from_millis(50);
/// An app that the user asked to see comes forward sooner, as soon as they do not type or click at that moment.
const BRIEFLY: Duration = Duration::from_millis(200);
/// So long what a step names may take to appear: in a window that has just been opened, and after any other step.
const OPENS: Duration = Duration::from_millis(3000);
const FOLLOWS: Duration = Duration::from_millis(1200);
/// So long the page that a link opens may take to be there, for whoever looks at it right after that.
const PAGE_COMES: Duration = Duration::from_millis(2500);
/// How apps call a document that nobody has named yet, and how long its window may take.
const NEW: [&str; 10] = [
    "untitled",
    "ohne titel",
    "sans titre",
    "sin t\u{ed}tulo",
    "senza titolo",
    "document1",
    "book1",
    "presentation1",
    "new document",
    "unnamed",
];
const NEW_WITHIN: Duration = Duration::from_millis(1000);
/// Space would do the same in many apps, but land in the text in others.
const PLAY_PAUSE: &str = "playpause";
/// How long the keyboard may take to follow a click.
const FOCUS_SETTLE: Duration = Duration::from_millis(300);
/// How long an app gets to take in what was done to it before the owner's app covers it again.
const TAKE_IN: Duration = Duration::from_millis(50);
/// How long an app that was used or started in the background is kept from coming forward by itself.
const KEEP_BACK: Duration = Duration::from_millis(600);
const KEEP_BACK_STARTED: Duration = Duration::from_millis(2500);

/// Run jobs on a thread of their own until every sender is gone. Returns once the input device is open.
pub fn start(jobs: mpsc::Receiver<Job>, shared: Arc<Shared>, owner: Arc<Store>, quiet: Quiet) -> Result<(), String> {
    let (ready, opened) = mpsc::channel();
    let work = move || {
        let mut worker = match Driver::new() {
            Ok(drv) => Worker {
                hands: Hands::new(drv, shared, owner),
                quiet,
                aimed: None,
                before: None,
                raised: None,
                sent: false,
                typed: Typed::default(),
                keep: None,
                pause: Pause::default(),
                fresh: None,
            },
            Err(e) => return drop(ready.send(Err(e))),
        };
        let _ = ready.send(Ok(()));
        while let Some(job) = worker.next(&jobs) {
            let result = worker.run(&job.steps, job.asker);
            // Free the worker before the reply, so a caller that gets it can send the next job.
            worker.hands.shared.busy.store(false, SeqCst);
            let _ = job.reply.send(result);
        }
    };
    let work = move || {
        this_thread(Rank::Answers);
        work()
    };
    thread::Builder::new().name("input".into()).spawn(work).map_err(|e| e.to_string())?;
    opened.recv().map_err(|e| e.to_string())?
}

/// Why something with the real mouse or keyboard went no further.
enum Halt {
    Stop(ActError),
    /// The owner used the mouse or keyboard.
    Owner,
}

impl From<ActError> for Halt {
    fn from(e: ActError) -> Halt {
        Halt::Stop(e)
    }
}

type Went<T = ()> = Result<T, Halt>;

/// The real mouse and keyboard, and who has them: the agent or the owner.
struct Hands {
    drv: Driver,
    shared: Arc<Shared>,
    owner: Arc<Store>,
    /// Whose actions these are, and what the others are using.
    asker: Asker,
    claims: Claims,
    /// The system's count of presses when it was last known to be right, and the agent's own presses since.
    counted: [u32; 2],
    ours: [u32; 2],
    /// Where the agent last left the cursor, and when it last used the mouse or keyboard.
    put: (i32, i32),
    used: Option<Instant>,
    /// How long this request has waited for the owner.
    waited: Duration,
    /// Nothing of the step in hand has gone out, and what it goes by was seen before a wait for the owner. So it begins anew
    /// after one.
    begins_anew: Cell<bool>,
    /// The owner said that this step may go on, also after it began anew.
    may_go_on: bool,
}

impl Hands {
    fn new(drv: Driver, shared: Arc<Shared>, owner: Arc<Store>) -> Hands {
        let (session, task, care) = (String::new(), Task::default(), Care::default());
        let asker = Asker { session, task, waits: Arc::new(|| false), since: 0, care };
        Hands {
            drv,
            shared,
            owner,
            asker,
            claims: Claims::default(),
            counted: [0; 2],
            ours: [0; 2],
            put: (0, 0),
            used: None,
            waited: Duration::ZERO,
            begins_anew: Cell::default(),
            may_go_on: false,
        }
    }

    /// Nothing may move any more, not even back to where it was: the owner or the user has ended it all. A client that is
    /// gone is no reason, because somebody has to tidy up after it.
    fn is_over(&self) -> bool {
        self.shared.is_halted(&self.asker) || self.shared.ended(&self.owner).is_err()
    }

    fn cursor(&self) -> Result<(i32, i32), ActError> {
        self.drv.location().map_err(internal)
    }

    /// From here on the cursor and the count of presses are as the owner left them.
    fn begin(&mut self) -> Result<(), ActError> {
        (self.put, self.counted, self.ours) = (self.cursor()?, desktop::presses(), [0; 2]);
        Ok(())
    }

    /// So long the owner's hands have to have been still. For what is pressed as it comes that is since the step began, and a step
    /// that went on for longer needs no more than any other.
    fn rest(&self, enough: Duration) -> Duration {
        self.asker.care.catches.map_or(enough, |since| enough.min(since.elapsed()))
    }

    /// Whether the owner moved the mouse or pressed something since the agent last used them.
    fn taken(&self) -> Result<bool, ActError> {
        let (x, y) = self.cursor()?;
        let (dx, dy) = (x - self.put.0, y - self.put.1);
        // Most systems count the agent's own presses too, so only more than those are the owner's.
        let now = desktop::presses();
        let pressed = [KEYS, BUTTONS].iter().any(|&k| now[k].wrapping_sub(self.counted[k]) > self.ours[k]);
        Ok(pressed || dx * dx + dy * dy > TAKEOVER_PX * TAKEOVER_PX)
    }

    fn are_still(&mut self, enough: Duration) -> Result<bool, ActError> {
        if self.used.is_some_and(|last| last.elapsed() < COUNTED) {
            // The system cannot tell the agent's hands from the owner's, but these can.
            return Ok(!self.taken()?);
        }
        let still = desktop::hands_off() >= self.rest(enough);
        if still {
            self.begin()?;
        }
        Ok(still)
    }

    /// Stop here if anybody ended this, or if the owner has the mouse or keyboard.
    fn clear(&mut self) -> Went {
        self.check()?;
        if self.taken()? { Err(Halt::Owner) } else { Ok(()) }
    }

    fn goto(&mut self, (x, y): Point) -> Went {
        // A drag is many moves, and the owner may pause or take the mouse between any two of them.
        self.clear()?;
        self.used = Some(Instant::now());
        if let Err(e) = self.drv.goto(x, y) {
            // The cursor may be elsewhere because the owner moved it just then.
            self.clear()?;
            return Err(internal(e).into());
        }
        self.put = self.cursor()?;
        Ok(())
    }

    /// Put the pointer back, also for a client that is gone.
    fn back_to(&mut self, (x, y): Point) {
        self.used = Some(Instant::now());
        let _ = self.drv.goto(x, y);
        self.put = self.cursor().unwrap_or(self.put);
    }

    fn pressed(&mut self, kind: usize) {
        self.ours[kind] += u32::from(desktop::COUNTS_OURS);
        self.used = Some(Instant::now());
    }
}

impl Stops for Hands {
    fn check(&self) -> Result<(), ActError> {
        self.shared.wanted(&self.asker)?;
        self.shared.ended(&self.owner)
    }

    fn still(&mut self) -> Result<(), ActError> {
        self.still_for(STILL)
    }

    fn uses(&mut self, app: &App) -> Result<(), ActError> {
        self.claims.take(app, &self.asker)
    }

    fn goes_out(&self) {
        self.begins_anew.set(false);
    }
}

impl Hands {
    /// Wait until the owner's hands are still. An action never tries again on its own what it had begun.
    fn still_for(&mut self, enough: Duration) -> Result<(), ActError> {
        self.check()?;
        if std::mem::take(&mut self.may_go_on) || self.are_still(enough)? {
            return Ok(());
        }
        if self.asker.is_background() || self.asker.care.catches.is_some() {
            // It waits elsewhere, so that the others can go on, or it is too late after a wait.
            return Err(ActError { later: true, ..ActError::new(409, AT_WORK) });
        }
        self.shared.go_on.store(false, SeqCst);
        self.shared.waiting.store(true, SeqCst);
        self.shared.epoch.fetch_add(1, SeqCst);
        let began = Instant::now();
        let mut moved = (self.cursor()?, began);
        let done = loop {
            let since = desktop::hands_off();
            let now = self.cursor()?;
            if now != moved.0 {
                moved = (now, Instant::now());
            }
            // Where the system does not say, a pointer that rests has to be enough.
            let still = if since == Duration::MAX { moved.1.elapsed() } else { since };
            let may_go_on = self.shared.go_on.swap(false, SeqCst);
            if may_go_on || still >= enough {
                self.may_go_on = may_go_on;
                break Ok(());
            }
            if self.waited + began.elapsed() >= PATIENCE {
                break fail(409, AT_WORK);
            }
            self.shared.doze(LOOK_AGAIN, &self.asker);
            if let Err(e) = self.check() {
                break Err(e);
            }
        };
        self.waited += began.elapsed();
        self.shared.waiting.store(false, SeqCst);
        self.used = None;
        self.begin()?;
        done?;
        if self.begins_anew.take() {
            return Err(ActError { later: true, ..ActError::new(409, AT_WORK) });
        }
        self.may_go_on = false;
        Ok(())
    }
}

/// How long something that a step names may take to appear after these steps. Before the first one nothing is under way.
fn appears_within(before: &[Step], is_part: bool) -> Duration {
    match before.last() {
        Some(Step { what: Do::OpenApp { .. } | Do::Open { .. }, .. }) => OPENS,
        None if !is_part => Duration::ZERO,
        _ => FOLLOWS,
    }
}

/// Whether the first of these steps clicks where the text of the next one is to go.
fn leads_to_text(steps: &[Step]) -> bool {
    let is_click = matches!(steps[0].what, Do::Click { button: Button::Left, count: 1, .. });
    let next = steps[1..].iter().find(|step| !matches!(step.what, Do::Wait(_)));
    is_click && steps[0].modifiers.is_empty() && matches!(next, Some(Step { what: Do::Type { into: None, .. }, .. }))
}

/// How things were before the agent took the mouse, to put them back.
struct Before {
    cursor: (i32, i32),
    app: Option<App>,
}

/// The app that the owner is in, and how often they had pressed something.
struct Owners {
    front: Option<App>,
    presses: [u32; 2],
}

impl Owners {
    fn now() -> Owners {
        Owners { front: desktop::front(), presses: desktop::presses() }
    }
}

/// How much of a text is out, and into which field it went.
#[derive(Default)]
struct Typed {
    pieces: usize,
    characters: usize,
    into: Option<quiet::Mark>,
}

/// The app that the owner is in stays in front until then.
struct Keep {
    front: App,
    back: App,
    until: Instant,
    counted: [u32; 2],
}

/// Carries out one step at a time and refuses the ones that would land in the wrong place.
struct Worker {
    hands: Hands,
    quiet: Quiet,
    /// The app that this client last clicked or typed into. Keys that name no app are meant for it.
    aimed: Option<App>,
    before: Option<Before>,
    /// The app that was brought forward for the real mouse or keyboard.
    raised: Option<App>,
    /// Some of the step in hand has gone out, so it must not begin again.
    sent: bool,
    typed: Typed,
    keep: Option<Keep>,
    /// What the wait after the step in hand goes by.
    pause: Pause,
    /// The app that the step before has opened, if it had no window until then.
    fresh: Option<App>,
}

impl Worker {
    /// The next job. Until it comes, the app that was used last is kept behind the owner's for a moment. The pointer that was
    /// needed for what comes one by one is put back when the last of it was pressed.
    fn next(&mut self, jobs: &mpsc::Receiver<Job>) -> Option<Job> {
        while self.keep.is_some() || self.before.is_some() {
            match jobs.recv_timeout(LOOK_AGAIN) {
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    self.keep_back();
                    if self.hands.shared.catching.load(SeqCst) == 0 {
                        self.put_back(false);
                    }
                }
                job => return job.ok(),
            }
        }
        jobs.recv().ok()
    }

    fn run(&mut self, steps: &[Step], asker: Asker) -> Did {
        if asker.who() != self.hands.asker.who() {
            // This client did not choose that app.
            self.aimed = self.hands.claims.last(&asker);
        }
        (self.hands.asker, self.hands.waited) = (asker, Duration::ZERO);
        self.quiet.hand.works_for(self.hands.asker.who());
        (self.pause, self.fresh) = (Pause::default(), None);
        let catches = self.hands.asker.care.catches.is_some();
        self.quiet.is_known = catches;
        let mut did = Vec::new();
        let shared = self.hands.shared.clone();
        let mut row = Row::new(steps, &self.hands.asker.session, &self.hands.asker.care, &shared.scenes);
        let done = steps.iter().enumerate().try_for_each(|(i, given)| {
            let found = self.come(given)?;
            let step = &found;
            // With a key held a link opens elsewhere.
            let is_click =
                matches!(step.what, Do::Click { button: Button::Left, count: 1, .. }) && step.modifiers.is_empty();
            let loads = is_click && self.hands.asker.care.loads && i + 1 == steps.len();
            let waits = loads || matches!(steps.get(i + 1), Some(Step { what: Do::Wait(_), .. }));
            // Nobody can do again what was pressed as it came.
            let is_kept = self.hands.asker.is_an_answer() && shared.record.is_on() && !catches;
            let mut on;
            let outcome = loop {
                let find = |at| self.quiet.window_meant(step, at, self.aimed.as_ref());
                row.before(i, step.window.is_some(), find, &|| self.hands.check())?;
                if waits && !matches!(step.what, Do::Wait(_)) {
                    self.pause = Pause::before(step, find(None));
                }
                self.quiet.called.take();
                self.quiet.found.take();
                self.quiet.leads = leads_to_text(&steps[i..]);
                self.quiet.appears = appears_within(&steps[..i], self.hands.asker.care.before > 0);
                self.hands.begins_anew.set(self.hands.asker.care.check);
                on = if is_kept || loads { self.quiet.about(step, self.aimed.as_ref()) } else { About::default() };
                let outcome = self.step(step);
                self.hands.goes_out();
                if !matches!(&outcome, Err(e) if e.later) || self.hands.asker.is_background() || catches {
                    break outcome;
                }
                row.again();
            };
            let named = self.quiet.called.take();
            row.went_to(self.quiet.found.take(), named.as_ref().or(on.called.as_ref()));
            let opens_page = loads && named.as_ref().or(on.called.as_ref()).is_some_and(|on| on.role == "link");
            self.quiet.called.set(named);
            if self.hands.asker.is_an_answer() {
                let named = self.note(step, outcome.is_ok());
                if let (true, Ok(outcome)) = (is_kept, &outcome) {
                    shared.record.add(Seen {
                        step: given.clone().found(None),
                        app: self.aimed.as_ref().map_or_else(String::new, |app| app.name.clone()),
                        is_quiet: outcome.by == By::Background,
                        on: named.or(on.called),
                        is_search: on.is_search,
                        is_secret: on.is_secret,
                    });
                }
            }
            did.push(outcome?);
            let has_worked = row.after(i, &|| self.hands.check())?;
            // Whoever wants to tell the owner has to know whether the last step was seen to work.
            let is_last = steps[i + 1..].iter().all(|step| matches!(step.what, Do::Wait(_)));
            if is_last && self.hands.asker.care.tells && (has_worked || row.claims()) {
                // What nobody can take back is believed only if it was seen, whatever its control says of itself.
                did[i].result = if has_worked { How::Done } else { How::Sent };
            }
            if opens_page {
                self.step(&Step { what: Do::Wait(PAGE_COMES), ..step.clone() })?;
            }
            Ok::<(), ActError>(())
        });
        if done.as_ref().is_err_and(|e| !e.comes) && self.hands.asker.is_an_answer() {
            shared.record.spoil();
        }
        row.end();
        if !catches {
            self.put_back(matches!(steps.last(), Some(Step { what: Do::Move(_), .. })) && done.is_ok());
        }
        self.quiet.rest();
        match done {
            Ok(()) => Ok(did),
            // Whatever failed because of it, the user's word is the reason.
            Err(e) if self.hands.shared.is_halted(&self.hands.asker) && !e.message.starts_with(STOPPED) => {
                Err(ActError { did, ..ActError::new(409, STOPPED) })
            }
            Err(e) => Err(ActError { did, ..e }),
        }
    }

    /// The step with the number of what it names, if that may still have to come. It is not waited for here, because the worker is
    /// there for everybody: then this ends with an error that says so.
    fn come(&self, step: &Step) -> Result<Step, ActError> {
        if step.within().is_none() {
            return Ok(step.clone());
        }
        self.hands.check()?;
        let check = |_| self.hands.check();
        Ok(quiet::comes(&self.quiet.elements, step, None, check)?.0)
    }

    /// For the eye, which learns from what its AI does. Gives what the step named, if it did.
    fn note(&self, step: &Step, worked: bool) -> Option<Called> {
        let mut deed = Deed { modifiers: step.modifiers.clone(), worked, ..Deed::default() };
        let named = self.quiet.called.take();
        deed.doing = match &step.what {
            Do::Wait(_) => return None,
            Do::Catch { .. } => Doing::Click,
            Do::Click { button, count, .. } => {
                let is_plain = *button == Button::Left && *count == 1 && step.modifiers.is_empty();
                deed.on = named.clone().filter(|_| is_plain);
                Doing::Click
            }
            Do::Key(key) => {
                deed.key = Some(key.clone());
                Doing::Key
            }
            Do::Type { .. } => Doing::Type,
            Do::Scroll { .. } => Doing::Scroll,
            Do::Drag { .. } => Doing::Drag,
            Do::OpenApp { .. } | Do::Open { .. } => Doing::Open,
            Do::Move(_) => Doing::Still,
        };
        deed.app = self.aimed.as_ref().map_or_else(String::new, |app| app.name.clone());
        self.quiet.hand.note(deed);
        named
    }

    fn step(&mut self, step: &Step) -> Result<Outcome, ActError> {
        self.hands.check()?;
        self.keep_back();
        let name = step.app.as_deref();
        let behind = self.hands.asker.is_background();
        let mode = match step.mode {
            Mode::Mouse if behind => return fail(409, NO_MOUSE),
            _ if behind => Mode::Background,
            mode => mode,
        };
        let fresh = if matches!(step.what, Do::Wait(_)) { None } else { self.fresh.take() };
        match &step.what {
            // Apps for documents begin with a new one, and nobody means two of them.
            Do::Key(key) if key.eq_ignore_ascii_case("n") && self.has_new_document(step, fresh.as_ref()) => {
                return background(How::Done);
            }
            Do::Wait(time) => {
                let app = self.aimed.clone().or_else(desktop::front);
                let find = || self.quiet.window_meant(step, None, app.as_ref());
                let hands = &self.hands;
                let doze = |time: Duration| {
                    hands.shared.doze(time.min(WAIT_CHECK), &hands.asker);
                    hands.check()
                };
                std::mem::take(&mut self.pause).until_ready(find, *time, doze)?;
                return background(How::Done);
            }
            Do::OpenApp { front } => return self.open_app(name.unwrap_or_default(), *front && !behind),
            Do::Open { which, front } => return self.open(which, name, *front && !behind),
            Do::Key(key) if key.eq_ignore_ascii_case(PLAY_PAUSE) => {
                self.hands.drv.play_pause().map_err(internal)?;
                return background(How::Sent);
            }
            Do::Type { into: Some(at @ Place::At(_)), text } => {
                let part = |what| Step { what, ..step.clone() };
                self.quiet.leads = true;
                let clicked = self.step(&part(Do::Click { at: at.clone(), button: Button::Left, count: 1 }))?;
                self.hands.goes_out();
                let typed = self.step(&part(Do::Type { into: None, text: text.clone() }))?;
                let by = if clicked.by == By::Mouse { By::Mouse } else { typed.by };
                return Ok(Outcome::of(by, if clicked.result == How::Sent { How::Sent } else { typed.result }));
            }
            // Only the real mouse can hover.
            Do::Move(_) if mode != Mode::Background => {}
            _ if mode == Mode::Mouse => {}
            _ => {
                let owners = Owners::now();
                match self.quiet.act(step, self.aimed.as_ref(), &mut self.hands) {
                    Ok(done) => {
                        self.keep(owners, &done.app, KEEP_BACK);
                        self.aimed = Some(done.app);
                        return background(done.how);
                    }
                    Err(No::Refused(e)) => return Err(e),
                    Err(No::NeedsFront(why)) if behind => return fail(409, format!("{why}; {NO_MOUSE}")),
                    Err(No::NeedsFront(why)) if mode != Mode::Auto => {
                        return fail(409, format!("{why}, and this request may not use the real mouse or keyboard"));
                    }
                    Err(No::NeedsFront(_)) => {}
                }
            }
        }
        self.with_mouse(step)?;
        Ok(Outcome::of(By::Mouse, How::Sent))
    }

    /// Without `front`, the app opens behind the ones that are there.
    fn open_app(&mut self, name: &str, front: bool) -> Result<Outcome, ActError> {
        if [crate::bar::NAME, crate::bar::BUNDLE_ID].iter().any(|bar| bar.eq_ignore_ascii_case(name.trim())) {
            return fail(409, BAR);
        }
        let found = running(name).ok();
        if found.as_ref().is_some_and(is_bar) {
            return fail(409, BAR);
        }
        if front {
            self.hands.still_for(BRIEFLY)?;
        }
        let owners = Owners::now();
        self.quiet.tell_open(name);
        let had_window = found.as_ref().is_some_and(desktop::has_window);
        let app = match found {
            Some(app) if front => desktop::raise(&app, None, &|| !self.hands.is_over()).map(|()| app),
            // One without a window is asked for one.
            Some(app) if desktop::has_window(&app) => Ok(app),
            _ => desktop::start(name, front, &|| self.hands.check().is_ok()),
        };
        self.hands.check()?;
        let app = app.or_else(|e| fail(409, e))?;
        match front {
            // The user wants to see it, so it stays.
            true => (self.before, self.raised) = (None, None),
            false => self.keep(owners, &app, KEEP_BACK_STARTED),
        }
        self.fresh = (!had_window).then(|| app.clone());
        self.aimed = Some(app);
        background(How::Done)
    }

    /// Whether this asks for a new document in an app that has just been opened with one. Its window may still have to come.
    fn has_new_document(&self, step: &Step, fresh: Option<&App>) -> bool {
        let Some(fresh) = fresh.filter(|_| step.modifiers == [quiet::command()]) else { return false };
        let is_it = step.app.as_deref().map_or(self.aimed.as_ref() == Some(fresh), |name| fresh.is(name));
        let began = Instant::now();
        while is_it && self.hands.check().is_ok() {
            match quiet::title(fresh) {
                Some(title) => return NEW.iter().any(|new| title.to_lowercase().starts_with(new)),
                None if began.elapsed() >= NEW_WITHIN => return false,
                None => sleep(LOOK_AGAIN),
            }
        }
        false
    }

    fn open(&mut self, which: &Which, app: Option<&str>, front: bool) -> Result<Outcome, ActError> {
        let path = match which {
            Which::At(path) => path.clone(),
            Which::Called(name) => files::called(name, &|| self.hands.check().is_ok()).or_else(|e| fail(409, e))?,
            Which::Page(_) => std::path::PathBuf::new(),
        };
        self.hands.check()?;
        if front {
            self.hands.still_for(BRIEFLY)?;
        }
        let owners = Owners::now();
        let (app, how) = match which {
            Which::Page(url) => self.quiet.open_url(url, app, front, &mut self.hands)?,
            _ => self.quiet.open(&path, app, front, &mut self.hands)?,
        };
        match front {
            true => (self.before, self.raised) = (None, None),
            false => self.keep(owners, &app, KEEP_BACK_STARTED),
        }
        self.aimed = Some(app);
        background(how)
    }

    /// Remember who was in front before `app` was used in the background.
    fn keep(&mut self, owners: Owners, app: &App, time: Duration) {
        let Some(front) = owners.front.filter(|front| front.pid != app.pid) else { return };
        self.keep = Some(Keep { front, back: app.clone(), until: Instant::now() + time, counted: owners.presses });
        self.keep_back();
    }

    /// Some apps come forward when one of their controls is used. The owner's app goes back in front, unless the
    /// owner pressed something and so may have brought the other one forward.
    fn keep_back(&mut self) {
        let Some(keep) = self.keep.take() else { return };
        if Instant::now() > keep.until || desktop::presses() != keep.counted || self.hands.is_over() {
            return;
        }
        let go_on = || !self.hands.is_over();
        // An open menu has the keyboard without its app being in front, and is not to be closed.
        if desktop::front().is_some_and(|now| now.pid == keep.back.pid)
            && desktop::raise(&keep.front, None, &go_on).is_err()
        {
            return;
        }
        self.keep = Some(keep);
    }

    /// Do it with the real mouse and keyboard. When the owner takes them before any of it went out, it waits for
    /// their hands to be still, looks at the place anew and begins again.
    fn with_mouse(&mut self, step: &Step) -> Result<(), ActError> {
        (self.sent, self.typed) = (false, Typed::default());
        loop {
            self.hands.check()?;
            if !self.hands.are_still(STILL)? {
                self.give_way();
            }
            self.hands.still()?;
            if self.before.is_none() {
                self.before = Some(Before { cursor: self.hands.cursor()?, app: desktop::front() });
                crate::trace(|| format!("the owner's app is {:?}", self.before.as_ref().and_then(|b| b.app.as_ref())));
            }
            match self.really(step) {
                Ok(()) => return Ok(()),
                Err(Halt::Stop(e)) => return Err(e),
                Err(Halt::Owner) if self.sent => {
                    let typed = self.so_far();
                    return fail(409, format!("{MIDWAY}{typed}"));
                }
                Err(Halt::Owner) => self.give_way(),
            }
        }
    }

    /// The owner wants to work: give them back the app that was in front, if ours still is.
    fn give_way(&mut self) {
        let before = self.before.take();
        let Some(raised) = self.raised.take() else { return };
        if let Some(app) = before.and_then(|before| before.app)
            && app.pid != raised.pid
            && has_keyboard(&raised)
        {
            let _ = desktop::raise(&app, None, &|| !self.hands.is_over());
        }
    }

    /// After the last step: the pointer and the app in front as they were.
    fn put_back(&mut self, leave_the_pointer: bool) {
        let Some(before) = &self.before else { return };
        let place = (before.cursor.0.into(), before.cursor.1.into());
        if !self.hands.is_over() {
            self.hands.shared.doze(TAKE_IN, &self.hands.asker);
        }
        if self.hands.is_over() {
            (self.before, self.raised) = (None, None);
            return;
        }
        if self.hands.taken().is_ok_and(|taken| !taken) && !leave_the_pointer {
            self.hands.back_to(place);
        }
        self.give_way();
    }

    fn really(&mut self, step: &Step) -> Went {
        let (want, at) = match &step.what {
            Do::Click { at, .. } | Do::Scroll { at, .. } => match (at, &step.app) {
                (Place::At(at), app) => (app.as_deref().map(running).transpose()?, *at),
                (place, app) => {
                    let (app, at) = self.quiet.point(app.as_deref(), place)?;
                    (Some(app), at)
                }
            },
            Do::Move(at) | Do::Drag { from: at, .. } => (step.app.as_deref().map(running).transpose()?, *at),
            _ => (step.app.as_deref().map(running).transpose()?, (0.0, 0.0)),
        };
        let want = want.as_ref();
        match &step.what {
            Do::Move(_) => {
                self.check_place(want, at)?;
                self.claim(want, at)?;
                self.holding(&step.modifiers, |w| w.hands.goto(at))
            }
            Do::Scroll { dx, dy, .. } => {
                self.claim(want, at)?;
                // The order of the windows can lag behind the keyboard, so the place alone does not tell enough.
                if let Some(want) = want
                    && hit(at).is_ok_and(|there| there.app.pid != want.pid || !has_keyboard(want))
                {
                    self.raise(want, Some(at))?;
                }
                self.check_place(want, at)?;
                self.tell(at, Doing::Scroll);
                self.hands.goto(at)?;
                self.holding(&step.modifiers, |w| {
                    w.hands.clear()?;
                    w.sent = true;
                    w.hands.goes_out();
                    Ok(w.hands.drv.scroll(*dx, *dy).map_err(internal)?)
                })
            }
            Do::Click { button, count, .. } => {
                let app = self.aim(want, at)?;
                self.tell(at, Doing::Click);
                self.hands.goto(at)?;
                self.holding(&step.modifiers, |w| w.click(&app, at, *button, *count))
            }
            Do::Drag { to, button, .. } => {
                let app = self.aim(want, at)?;
                // Without a name, a drag may end in another app: that is how a file goes from one to the other.
                self.check_place(want, *to)?;
                self.claim(want, *to)?;
                self.tell(at, Doing::Drag);
                self.hands.goto(at)?;
                self.holding(&step.modifiers, |w| w.drag(&app, at, *to, *button))
            }
            Do::Type { into, text } => {
                let app = match into {
                    Some(place) => {
                        let (app, at) = self.quiet.point(step.app.as_deref(), place)?;
                        self.aim(Some(&app), at)?;
                        if self.typed.pieces == 0 {
                            self.hands.goto(at)?;
                            self.click(&app, at, Button::Left, 1)?;
                            self.sent = false;
                        }
                        self.keys_for(Some(&app))?
                    }
                    None => self.keys_for(want)?,
                };
                self.tell_keys(&app, Doing::Type);
                let is_choice = text.ends_with(['\n', '\r']) && quiet::is_in_closed_box(&app);
                self.type_text(&app, if is_choice { text.trim_end() } else { text })
            }
            Do::Key(key) => {
                let app = self.keys_for(want)?;
                self.check_keys(&app)?;
                if quiet::is_return(key) && step.modifiers.is_empty() && quiet::is_in_closed_box(&app) {
                    return Ok(());
                }
                self.tell_keys(&app, Doing::Key);
                self.holding(&step.modifiers, |w| {
                    w.hands.clear()?;
                    w.sent = true;
                    w.hands.goes_out();
                    w.hands.pressed(KEYS);
                    let done = w.hands.drv.key(key, app.pid).map_err(internal);
                    sleep(KEYS_SETTLE);
                    Ok(done?)
                })
            }
            Do::Catch { .. } | Do::Wait(_) | Do::OpenApp { .. } | Do::Open { .. } => Ok(()),
        }
    }

    fn tell(&self, at: Point, doing: Doing) {
        let app = self.aimed.as_ref().map_or("", |app| &app.name);
        self.quiet.hand.tell(at, doing, app, By::Mouse);
    }

    fn tell_keys(&self, app: &App, doing: Doing) {
        self.quiet.hand.tell(quiet::keys_at(app), doing, &app.name, By::Mouse);
    }

    /// Hold modifier keys for one action.
    fn holding(&mut self, modifiers: &[Modifier], action: impl FnOnce(&mut Self) -> Went) -> Went {
        let held = self.hands.drv.hold(modifiers).map_err(|e| internal(e).into());
        let done = held.and_then(|()| action(self));
        if !modifiers.is_empty() {
            // An app may look at the keys only when it handles the end of the action.
            sleep(KEYS_SETTLE);
        }
        // Never leave a key held, even when the action failed.
        done.and(self.hands.drv.let_go().map_err(|e| internal(e).into()))
    }

    fn click(&mut self, app: &App, at: Point, button: Button, count: u32) -> Went {
        for nth in 1..=count {
            if nth > 1 {
                sleep(Duration::from_millis(40));
            }
            self.pressing(app, at, button, nth, |_| {
                sleep(Duration::from_millis(20));
                Ok(())
            })?;
        }
        Ok(())
    }

    fn drag(&mut self, app: &App, from: Point, to: Point, button: Button) -> Went {
        sleep(Duration::from_millis(30));
        self.pressing(app, from, button, 1, |w| {
            for step in 1..=8 {
                let t = step as f64 / 8.0;
                sleep(Duration::from_millis(15));
                w.hands.goto((from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t))?;
            }
            sleep(Duration::from_millis(30));
            Ok(())
        })
    }

    /// Press at `at`, where the cursor already is, if `app` is still there, and release after `then`.
    fn pressing(
        &mut self,
        app: &App,
        at: Point,
        button: Button,
        nth: u32,
        then: impl FnOnce(&mut Self) -> Went,
    ) -> Went {
        let there = hit(at)?.app;
        if there.pid != app.pid {
            return Ok(not_there(&there, &app.name)?);
        }
        self.hands.clear()?;
        self.aimed = Some(there);
        self.sent = true;
        self.hands.goes_out();
        quiet::forget_field();
        self.hands.pressed(BUTTONS);
        let pressed = self.hands.drv.press(button, nth).map_err(|e| internal(e).into());
        let done = pressed.and_then(|()| then(self));
        // Never leave the button held, even when a move failed.
        done.and(self.hands.drv.release(button, nth).map_err(|e| internal(e).into()))
    }

    /// The app that a press at `at` is meant for, brought to the front if it was not there.
    fn aim(&mut self, want: Option<&App>, at: Point) -> Went<App> {
        let there = hit(at)?;
        let app = want.unwrap_or(&there.app).clone();
        self.hands.uses(&app)?;
        if there.app.pid != app.pid || (there.needs_front && !has_keyboard(&app)) {
            self.raise(&app, Some(at))?;
        }
        self.aimed = Some(app.clone());
        Ok(app)
    }

    /// The app that is meant, or the one at this place, is not in the hands of another task.
    fn claim(&mut self, want: Option<&App>, at: Point) -> Result<(), ActError> {
        match (want, desktop::at(at.0, at.1)) {
            (Some(app), _) => self.hands.uses(app),
            (None, Ok(there)) => self.hands.uses(&there.app),
            (None, Err(_)) => Ok(()),
        }
    }

    /// Whatever is at `at` is not Eyeline's bar and, with an app named, is that app.
    fn check_place(&self, want: Option<&App>, at: Point) -> Result<(), ActError> {
        let Some(want) = want else {
            return desktop::at(at.0, at.1).map_or(Ok(()), |there| not_the_bar(&there.app));
        };
        let there = hit(at)?.app;
        if there.pid == want.pid { Ok(()) } else { not_there(&there, &want.name) }
    }

    fn raise(&mut self, app: &App, at: Option<Point>) -> Went {
        if is_bar(app) {
            return Ok(fail(409, BAR)?);
        }
        let raised = desktop::raise(app, at, &|| !self.hands.is_over());
        if self.hands.is_over() {
            self.hands.check()?;
        }
        raised.or_else(|e| fail(409, format!("{e}; nothing was clicked or typed")))?;
        (self.raised, self.keep) = (Some(app.clone()), None);
        self.aimed = Some(app.clone());
        // Coming forward takes a moment, in which the owner may have paused eyeline or taken the mouse.
        self.hands.clear()
    }

    /// The app that the coming keys are meant for, brought to the front.
    fn keys_for(&mut self, want: Option<&App>) -> Went<App> {
        let Some(app) = want.or(self.aimed.as_ref()).cloned() else {
            let now = desktop::keyboard_target().map_or("an unknown app".into(), |now| now.name);
            return Ok(fail(409, format!("{now} has the keyboard, and you have not chosen an app yet; {CHOOSE}"))?);
        };
        self.hands.uses(&app)?;
        let began = Instant::now();
        while !has_keyboard(&app) && self.raised.as_ref() == Some(&app) && began.elapsed() < FOCUS_SETTLE {
            sleep(KEYS_SETTLE);
        }
        if !has_keyboard(&app) {
            self.raise(&app, None)?;
        }
        if !quiet::take_keys(&app) {
            return Ok(fail(409, format!("the field in {} does not take the keyboard; {CHOOSE}", app.name))?);
        }
        self.aimed = Some(app.clone());
        Ok(app)
    }

    /// Right before keys go out: they would reach `app`, and nobody has stopped the agent.
    fn check_keys(&mut self, app: &App) -> Went {
        self.hands.clear()?;
        if desktop::may_be_secret() {
            return Ok(fail(409, quiet::SECRET)?);
        }
        Ok(match desktop::keyboard_target() {
            Ok(now) if now.pid == app.pid && is_bar(&now) => fail(409, BAR),
            Ok(now) if now.pid == app.pid => Ok(()),
            Ok(now) => fail(409, format!("{} has the keyboard now, not {}; {CHOOSE}", now.name, app.name)),
            Err(e) => fail(409, format!("cannot tell which app has the keyboard ({e}); {CHOOSE}")),
        }?)
    }

    fn type_text(&mut self, app: &App, text: &str) -> Went {
        if self.typed.pieces > 0 && (self.typed.into.is_none() || quiet::mark(app) != self.typed.into) {
            let typed = self.so_far();
            return Ok(fail(409, format!("{MIDWAY}{typed}"))?);
        }
        for piece in pieces(text).skip(self.typed.pieces) {
            let field = quiet::mark(app);
            match self.check_keys(app) {
                Ok(()) => self.typed.into = field,
                Err(Halt::Stop(e)) => {
                    let typed = self.so_far();
                    return Ok(fail(e.status, e.message + &typed)?);
                }
                Err(Halt::Owner) => return Err(Halt::Owner),
            }
            // Not one of our presses: macOS does not count what is sent straight to an app, nor Windows what is ours.
            self.hands.goes_out();
            let is_return = matches!(piece, "\n" | "\r" | "\r\n") && self.typed.pieces > 0;
            if is_return && quiet::focused(app).is_some_and(|field| field.is_address()) {
                // What the browser has added to the address is selected, and goes away with this.
                sleep(quiet::COMPLETES);
                self.hands.pressed(KEYS);
                self.hands.drv.key("delete", app.pid).map_err(internal)?;
            }
            self.hands.drv.text(piece, app.pid).map_err(internal)?;
            self.typed.pieces += 1;
            self.typed.characters += piece.chars().count();
            sleep(KEYS_SETTLE);
        }
        Ok(())
    }

    fn so_far(&self) -> String {
        match self.typed.characters {
            0 => String::new(),
            n => format!(" (the first {n} characters were typed)"),
        }
    }
}

fn background(result: How) -> Result<Outcome, ActError> {
    Ok(Outcome::of(By::Background, result))
}

fn internal(e: String) -> ActError {
    ActError::new(500, e)
}

/// What a character counts that the keyboard may not have. On Linux a key has to be lent for it, which takes 12 ms, and a
/// piece of text is not to go on for long after the user has said stop.
const SLOW_UNITS: usize = 10;
const MIDWAY: &str = "the owner used the mouse or keyboard in the middle of this action, so it was left half done; look \
                      again before you go on";
const CHOOSE: &str = "click where the keys should go, or name the app in \"app\"";

fn hit((x, y): Point) -> Result<Hit, ActError> {
    let there = desktop::at(x, y)
        .or_else(|e| fail(409, format!("cannot tell which app is at that point ({e}); it was left alone")))?;
    not_the_bar(&there.app)?;
    Ok(there)
}

/// No picture shows the bar, so an agent cannot know that it is in the way.
fn not_the_bar(there: &App) -> Result<(), ActError> {
    if !is_bar(there) {
        return Ok(());
    }
    fail(
        409,
        "Eyeline's own bar covers that place, which your pictures do not show; work elsewhere or with the keyboard, \
         or ask the user to move the bar",
    )
}

fn not_there<T>(there: &App, want: &str) -> Result<T, ActError> {
    let there = &there.name;
    fail(
        409,
        format!(
            "{there} is at that point, not {want}, so it was left alone; look at a new frame, or leave out \"app\""
        ),
    )
}

fn has_keyboard(app: &App) -> bool {
    desktop::keyboard_target().is_ok_and(|now| now.pid == app.pid)
}

/// Text cut into runs short enough for one key event each. A line break or a tab is a piece of its own: it can
/// move the keyboard to another field, so the keyboard is looked at again before the text after it.
fn pieces(mut text: &str) -> impl Iterator<Item = &str> {
    std::iter::from_fn(move || {
        let mut units = 0;
        let end = text.find(['\n', '\r', '\t']).unwrap_or(text.len());
        let end = match end {
            0 if text.starts_with("\r\n") => 2,
            0 => text.len().min(1),
            _ => text[..end]
                .char_indices()
                .find(|(_, c)| {
                    let is_slow = cfg!(target_os = "linux") && !c.is_ascii();
                    units += if is_slow { SLOW_UNITS } else { c.len_utf16() };
                    units > PIECE_UNITS
                })
                .map_or(end, |(i, _)| i),
        };
        let (piece, rest) = text.split_at(end);
        text = rest;
        (!piece.is_empty()).then_some(piece)
    })
}

#[cfg(test)]
mod tests {
    use super::super::Input;
    use super::super::driver::{DESKTOP, Desktop, desktop};
    use super::super::tests::{act, published_frame};
    use super::*;
    use crate::hub::{Hub, lock};
    use crate::quiet::{Facts, desk::Part};
    use serde_json::{Value, json};
    use std::ops::Range;
    use std::path::PathBuf;
    use std::sync::MutexGuard;

    /// An agent that is shown a 1920x1080 screen, which starts at (100, 50), as 1280x720 pixels.
    struct Agent {
        hub: Arc<Hub>,
        input: Input,
        owner: Arc<Store>,
        home: PathBuf,
        _turn: MutexGuard<'static, ()>,
    }

    fn agent(windows: &[(&str, Range<i32>)]) -> Agent {
        let (_turn, hub) = (desktop(windows), Hub::new());
        published_frame(&hub, 1);
        let home = std::env::temp_dir().join(format!("eyeline-worker-{}", std::process::id()));
        let owner = Store::open(home.join("settings.json")).unwrap();
        Agent { input: Input::start(true, owner.clone()).ok().unwrap(), hub, owner, home, _turn }
    }

    impl Drop for Agent {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.home);
        }
    }

    impl Agent {
        /// What the apps received from the real mouse and keyboard, or why the request was refused.
        fn act(&self, mut body: Value) -> Result<Vec<String>, (u16, String)> {
            match &mut body {
                Value::Array(actions) => actions.iter_mut().for_each(|action| action["mode"] = "mouse".into()),
                action => action["mode"] = "mouse".into(),
            }
            let done = act(&self.input, &self.hub, body);
            done.map(|_| received()).map_err(|e| (e.status, e.message))
        }

        fn refused(&self, body: Value, because: &[&str]) {
            let (status, message) = self.act(body).unwrap_err();
            assert_eq!(status, 409, "{message}");
            assert!(because.iter().all(|part| message.contains(part)), "{message}");
        }
    }

    fn change(f: impl FnOnce(&mut Desktop)) {
        f(&mut lock(&DESKTOP));
    }

    fn after_the_next_key_or_press(f: impl FnOnce(&mut Desktop) + Send + 'static) {
        change(|now| now.next = Some(Box::new(f)));
    }

    fn received() -> Vec<String> {
        std::mem::take(&mut lock(&DESKTOP).got)
    }

    fn nothing_arrived() {
        assert_eq!(received(), [""; 0]);
    }

    /// The browser covers the left half of the screen; the editor covers all of it, behind.
    const BROWSER_IN_FRONT: &[(&str, Range<i32>)] = &[("Browser", 0..1060), ("Editor", 0..2020)];
    const EDITOR_IN_FRONT: &[(&str, Range<i32>)] = &[("Editor", 0..2020), ("Browser", 0..2020)];
    const LEFT: i32 = 100;
    const RIGHT: i32 = 1000;

    #[test]
    fn a_click_brings_the_app_under_it_forward_and_later_keys_go_there() {
        let agent = agent(BROWSER_IN_FRONT);
        let got = agent.act(json!([{"type": "click", "x": RIGHT, "y": 9}, {"type": "type", "text": "hi"}])).unwrap();
        assert_eq!(got, ["Editor got Left press 1", "Editor got Left release 1", "Editor got \"hi\""]);
        assert_eq!(agent.act(json!({"type": "key", "key": "s", "modifiers": ["cmd"]})).unwrap(), ["Editor got Meta+s"]);
    }

    #[test]
    fn a_click_that_cannot_bring_its_app_forward_is_not_sent() {
        let agent = agent(BROWSER_IN_FRONT);
        change(|now| now.stuck = true);
        agent.refused(
            json!({"type": "click", "x": RIGHT, "y": 9}),
            &["Editor did not come to the front", "nothing was"],
        );
        // The browser kept the keyboard, so the keys that were to follow stay out of it.
        agent.refused(json!({"type": "type", "text": "hi"}), &["Browser has the keyboard"]);
        nothing_arrived();
    }

    #[test]
    fn a_named_app_is_uncovered_before_the_click_and_nothing_else_is_clicked() {
        let agent = agent(BROWSER_IN_FRONT);
        let got = agent.act(json!({"type": "click", "x": LEFT, "y": 9, "app": "editor", "count": 2})).unwrap();
        assert_eq!(got, ["press 1", "release 1", "press 2", "release 2"].map(|c| format!("Editor got Left {c}")));

        // The browser has no window on the right, so the editor is still what is there.
        for body in [
            json!({"type": "click", "x": RIGHT, "y": 9, "app": "Browser"}),
            json!({"type": "drag", "from": [LEFT, 9], "to": [RIGHT, 9], "app": "Browser"}),
            json!({"type": "scroll", "x": RIGHT, "y": 9, "dy": 1, "app": "Browser"}),
            json!({"type": "move", "x": RIGHT, "y": 9, "app": "Browser"}),
        ] {
            agent.refused(body, &["Editor is at that point, not Browser"]);
        }
        agent.refused(json!({"type": "click", "x": LEFT, "y": 9, "app": "Mail"}), &["no running app", "Mail"]);
        nothing_arrived();
    }

    #[test]
    fn a_wheel_for_a_named_app_turns_only_once_that_app_is_in_front() {
        let agent = agent(BROWSER_IN_FRONT);
        // The order of the windows still shows the editor on top, although the browser has just come forward.
        change(|now| now.apps.reverse());
        after_the_next_key_or_press(|now| assert_eq!(now.keyboard, Some(2)));
        let scroll = json!({"type": "scroll", "x": LEFT, "y": 9, "dy": 1, "app": "Editor"});
        assert_eq!(agent.act(scroll).unwrap(), ["Editor got scroll 0 1"]);
        assert!(lock(&DESKTOP).next.is_none());
        assert_eq!(lock(&DESKTOP).keyboard, Some(1), "and the browser is back afterwards");
    }

    #[test]
    fn nothing_the_mouse_does_reaches_the_bar_that_no_picture_shows() {
        let agent = agent(&[("Bar", 0..500), ("Editor", 0..2020)]);
        // It floats above the editor, which has the keyboard.
        change(|now| (now.apps[0].0.bundle_id, now.keyboard) = (Some("dev.eyeline.bar".into()), Some(2)));
        for body in [
            json!({"type": "click", "x": LEFT, "y": 9}),
            json!({"type": "click", "x": LEFT, "y": 9, "app": "Editor"}),
            json!({"type": "drag", "from": [LEFT, 9], "to": [RIGHT, 9]}),
            json!({"type": "drag", "from": [RIGHT, 9], "to": [LEFT, 9]}),
            json!({"type": "scroll", "x": LEFT, "y": 9, "dy": 1}),
            json!({"type": "move", "x": LEFT, "y": 9}),
        ] {
            agent.refused(body, &["Eyeline's own bar covers that place", "keyboard", "ask the user to move the bar"]);
        }
        nothing_arrived();
        assert_eq!(agent.act(json!({"type": "click", "x": RIGHT, "y": 9})).unwrap()[0], "Editor got Left press 1");
    }

    #[test]
    fn no_action_brings_the_bar_forward_or_starts_it_or_types_into_it() {
        let agent = agent(&[("Bar", 0..0), ("Editor", 0..2020)]);
        let keyboard = |pid| {
            change(move |now| (now.apps[0].0.bundle_id, now.keyboard) = (Some("dev.eyeline.bar".into()), Some(pid)))
        };
        let refused = |body: Value| agent.refused(body, &["Eyeline's own bar is for the user alone", "another app"]);
        for app in ["Bar", "dev.eyeline.bar"] {
            for has_keyboard in [1, 2] {
                keyboard(has_keyboard);
                refused(json!({"type": "open_app", "app": app}));
                refused(json!({"type": "key", "key": "enter", "app": app}));
                refused(json!({"type": "type", "text": "yes", "app": app}));
            }
            refused(json!({"type": "click", "x": RIGHT, "y": 9, "app": app}));
            assert_eq!(lock(&DESKTOP).keyboard, Some(2), "it did not come forward");
        }
        nothing_arrived();

        change(|now| {
            now.apps.remove(0);
            now.installed = Some("Eyeline Bar");
        });
        refused(json!({"type": "open_app", "app": "eyeline bar"}));
        assert_eq!(lock(&DESKTOP).apps.len(), 1, "it was not started");
    }

    #[test]
    fn a_double_click_stops_when_another_window_covers_the_spot() {
        let agent = agent(EDITOR_IN_FRONT);
        after_the_next_key_or_press(|now| now.apps.reverse());
        agent.refused(
            json!({"type": "click", "x": LEFT, "y": 9, "count": 2}),
            &["Browser is at that point, not Editor"],
        );
        assert!(!received().iter().any(|got| got.contains("press 2")));
    }

    #[test]
    fn a_point_where_nobody_knows_the_app_is_not_clicked() {
        let agent = agent(&[("Editor", 0..500)]);
        agent.refused(json!({"type": "click", "x": RIGHT, "y": 9}), &["cannot tell which app"]);
        nothing_arrived();
    }

    #[test]
    fn keys_before_any_click_or_app_are_refused_and_name_who_would_get_them() {
        let agent = agent(BROWSER_IN_FRONT);
        for keys in [json!({"type": "type", "text": "hi"}), json!({"type": "key", "key": "a", "modifiers": ["cmd"]})] {
            agent.refused(keys, &["Browser has the keyboard", "click", "\"app\""]);
        }
        nothing_arrived();
        // Moving and scrolling choose no app.
        agent
            .act(json!([{"type": "move", "x": LEFT, "y": 9}, {"type": "scroll", "x": LEFT, "y": 9, "dy": 1}]))
            .unwrap();
        agent.refused(json!({"type": "type", "text": "hi"}), &["Browser has the keyboard"]);
    }

    #[test]
    fn keys_that_name_an_app_bring_it_forward_first() {
        let agent = agent(BROWSER_IN_FRONT);
        assert_eq!(agent.act(json!({"type": "type", "text": "hi", "app": "Editor"})).unwrap(), ["Editor got \"hi\""]);
        assert_eq!(agent.act(json!({"type": "key", "key": "enter"})).unwrap(), ["Editor got enter"]);
        change(|now| (now.stuck, now.keyboard) = (true, Some(1)));
        agent.refused(json!({"type": "key", "key": "enter", "app": "Editor"}), &["did not come to the front"]);
        agent.refused(json!({"type": "key", "key": "enter", "app": "Mail"}), &["no running app", "Mail"]);
        nothing_arrived();
    }

    #[test]
    fn keys_go_to_the_app_that_was_chosen_also_when_the_owner_uses_another_one_by_now() {
        let agent = agent(BROWSER_IN_FRONT);
        agent.act(json!({"type": "open_app", "app": "Editor"})).unwrap();
        for keyboard in [Some(1), None] {
            change(|now| now.keyboard = keyboard);
            assert_eq!(agent.act(json!({"type": "type", "text": "hi"})).unwrap(), ["Editor got \"hi\""]);
        }
        change(|now| (now.stuck, now.keyboard) = (true, Some(1)));
        agent.refused(json!({"type": "key", "key": "enter"}), &["Editor did not come to the front"]);
        nothing_arrived();
    }

    #[test]
    fn the_keyboard_may_follow_a_click_a_moment_late() {
        let agent = agent(EDITOR_IN_FRONT);
        after_the_next_key_or_press(|now| {
            now.keyboard = None;
            thread::spawn(|| {
                sleep(Duration::from_millis(100));
                change(|now| now.keyboard = Some(1));
            });
        });
        let got = agent.act(json!([{"type": "click", "x": LEFT, "y": 9}, {"type": "type", "text": "hi"}])).unwrap();
        assert_eq!(got.last().unwrap(), "Editor got \"hi\"");
    }

    /// The face takes two of the 20 units that fit in one key event, so the first piece ends before it.
    const LONG: &str = "Twenty characters..\u{1F600}and the rest of a long text";

    fn typing() -> Value {
        json!({"type": "type", "text": LONG, "app": "Editor"})
    }

    #[test]
    fn line_breaks_and_tabs_are_keys_of_their_own() {
        let cut: Vec<_> = pieces("one\ntwo\tthree\r\n\nend").collect();
        assert_eq!(cut, ["one", "\n", "two", "\t", "three", "\r\n", "\n", "end"]);
    }

    #[test]
    fn real_keys_do_not_go_to_an_app_that_does_not_say_what_has_its_keyboard() {
        let agent = agent(EDITOR_IN_FRONT);
        change(|now| now.keeps_silent = true);
        let text = json!({"type": "type", "text": "x", "app": "Editor"});
        agent.refused(text.clone(), &["nothing can be typed"]);
        assert!(received().is_empty());
        change(|now| now.keeps_silent = false);
        after_the_next_key_or_press(|now| now.keeps_silent = true);
        agent.refused(json!({"type": "type", "text": "\tsecret", "app": "Editor"}), &["nothing can be typed"]);
        assert_eq!(received(), ["Editor got \"\\t\""]);
    }

    #[test]
    fn a_tab_into_a_password_field_ends_the_typing() {
        let agent = agent(EDITOR_IN_FRONT);
        after_the_next_key_or_press(|now| now.password_field = true);
        agent.refused(
            json!({"type": "type", "text": "\tsecret", "app": "Editor"}),
            &["a password field has the keyboard"],
        );
        assert_eq!(received(), ["Editor got \"\\t\""]);
    }

    #[test]
    fn text_on_its_way_stays_out_of_an_app_that_comes_forward() {
        let agent = agent(EDITOR_IN_FRONT);
        change(|now| now.meanwhile = Some(Box::new(|now| now.keyboard = Some(2))));
        agent.refused(typing(), &["Browser has the keyboard now", "the first 19 characters were typed"]);
        assert_eq!(received(), ["Editor got \"Twenty characters..\""]);
    }

    #[test]
    fn long_text_stops_as_soon_as_the_keyboard_moves() {
        let agent = agent(EDITOR_IN_FRONT);
        let whole: String = agent.act(typing()).unwrap().iter().map(|got| got.split('"').nth(1).unwrap()).collect();
        assert_eq!(whole, LONG);

        after_the_next_key_or_press(|now| now.keyboard = Some(2));
        agent.refused(typing(), &["Browser has the keyboard now", "the first 19 characters were typed"]);
        assert_eq!(received(), ["Editor got \"Twenty characters..\""]);
    }

    #[test]
    fn a_pause_or_a_human_stops_a_drag_and_a_triple_click_midway() {
        let drag = || json!({"type": "drag", "from": [LEFT, 9], "to": [RIGHT, 9]});
        let triple = || json!({"type": "click", "x": LEFT, "y": 9, "count": 3});
        let one_click = ["Editor got Left press 1", "Editor got Left release 1"];
        for body in [drag(), triple()] {
            let agent = agent(EDITOR_IN_FRONT);
            let owner = agent.owner.clone();
            after_the_next_key_or_press(move |_| drop(owner.update(|s| s.paused = true).unwrap()));
            assert_eq!(agent.act(body.clone()).unwrap_err().0, 403, "{body}");
            assert_eq!(received(), one_click, "{body}");
            let (at, start) = (lock(&DESKTOP).cursor.0, 100 + LEFT * 3 / 2);
            assert!((at - start).abs() <= 2, "the pointer went on to {at} from {start}");
        }
        for body in [drag(), triple()] {
            let agent = agent(EDITOR_IN_FRONT);
            after_the_next_key_or_press(|now| now.cursor = (900, 900));
            // Half of it is done, so nobody can say what a second try would do.
            agent.refused(body.clone(), &["the owner used the mouse", "half done", "look again"]);
            assert_eq!(received(), one_click, "{body}");
            assert_eq!(lock(&DESKTOP).cursor, (900, 900), "{body}");
        }
    }

    #[test]
    fn a_key_or_click_of_the_owner_between_two_actions_only_makes_the_agent_wait() {
        let agent = agent(EDITOR_IN_FRONT);
        let click = json!({"type": "click", "x": LEFT, "y": 9, "count": 3});
        let keys = json!([{"type": "key", "key": "a", "app": "Editor"}, {"type": "key", "key": "b"}]);
        for _ in 0..3 {
            agent.act(typing()).unwrap();
            agent.act(click.clone()).unwrap();
            agent.act(keys.clone()).unwrap();
        }
        assert_eq!(agent.input.human_epoch(), 0, "its own keys and clicks are not the owner's");
        for (kind, waits) in [(KEYS, 1), (BUTTONS, 2)] {
            after_the_next_key_or_press(move |now| now.pressed[kind] += 1);
            assert_eq!(agent.act(keys.clone()).unwrap(), ["Editor got a", "Editor got b"]);
            assert_eq!(agent.input.human_epoch(), waits);
        }
        after_the_next_key_or_press(|now| (now.pressed[KEYS], now.owner_busy) = (now.pressed[KEYS] + 1, true));
        agent.refused(keys, &["the whole time"]);
        assert_eq!(received(), ["Editor got a"]);
    }

    #[test]
    fn a_long_text_pauses_for_the_owner_and_goes_on_where_it_was_in_the_same_field() {
        let agent = agent(EDITOR_IN_FRONT);
        let text = json!({"type": "type", "text": LONG, "app": "Editor"});
        after_the_next_key_or_press(|now| now.pressed[KEYS] += 1);
        // Nobody can say which field has the keyboard, so the rest might land anywhere.
        agent.refused(text.clone(), &["half done", "the first 19 characters were typed"]);
        assert_eq!(received().len(), 1);

        let field = |label: &str, focused| Part {
            pid: 1,
            facts: Facts { role: "AXTextArea".into(), label: label.into(), focused, ..Facts::default() },
            ..Part::default()
        };
        change(|now| now.parts = vec![Part::default(), field("Letter", true), field("Search", false)]);
        after_the_next_key_or_press(|now| now.pressed[KEYS] += 1);
        let whole: String = agent.act(text.clone()).unwrap().iter().map(|got| got.split('"').nth(1).unwrap()).collect();
        assert_eq!(whole, LONG);

        after_the_next_key_or_press(|now| {
            now.pressed[KEYS] += 1;
            (now.parts[1].facts.focused, now.parts[2].facts.focused) = (false, true);
        });
        agent.refused(text, &["half done", "the first 19 characters were typed"]);
    }

    #[test]
    fn presses_that_the_system_counts_late_are_still_the_agents_own() {
        let agent = agent(EDITOR_IN_FRONT);
        change(|now| now.counts_late = true);
        let key = json!([{"type": "key", "key": "a", "app": "Editor"}, {"type": "wait", "ms": 1}]);
        agent.act(json!([key[0], key[0], key[0]])).unwrap();
        after_the_next_key_or_press(|now| now.pressed[KEYS] += 4);
        agent.act(key).unwrap();
    }

    #[test]
    fn an_owner_who_moves_while_the_agent_aims_only_makes_it_aim_again() {
        let agent = agent(EDITOR_IN_FRONT);
        change(|now| now.tug = Some((1700, 900)));
        let got = agent.act(json!({"type": "click", "x": LEFT, "y": 9})).unwrap();
        assert_eq!(got, ["Editor got Left press 1", "Editor got Left release 1"]);
        assert_eq!(agent.input.human_epoch(), 1);
        assert_eq!(lock(&DESKTOP).cursor, (1700, 900), "back where the owner left it");
    }

    #[test]
    fn the_pointer_and_the_app_of_the_owner_are_put_back() {
        let agent = agent(BROWSER_IN_FRONT);
        change(|now| now.cursor = (333, 444));
        let click = json!({"type": "click", "x": RIGHT, "y": 9});
        agent.act(json!([click, {"type": "type", "text": "hi"}, click])).unwrap();
        change(|now| assert_eq!((now.cursor, now.keyboard), ((333, 444), Some(1))));

        // An owner who goes to a third app meanwhile stays there.
        change(|now| now.next = Some(Box::new(|now| now.keyboard = None)));
        agent.act(click.clone()).unwrap();
        change(|now| assert_eq!(now.keyboard, None));
    }

    #[test]
    fn ending_waits_until_the_button_is_up_and_lets_nothing_new_begin() {
        let agent = agent(EDITOR_IN_FRONT);
        let (pressed, down) = mpsc::channel();
        after_the_next_key_or_press(move |_| pressed.send(()).unwrap());
        thread::scope(|s| {
            let drag = s.spawn(|| agent.act(json!({"type": "drag", "from": [LEFT, 9], "to": [RIGHT, 9]})));
            down.recv().unwrap();
            agent.input.end();
            assert_eq!(received(), ["Editor got Left press 1", "Editor got Left release 1"]);
            assert_eq!(drag.join().unwrap().unwrap_err().0, 503);
        });
        assert_eq!(agent.act(json!({"type": "type", "text": "hi"})).unwrap_err().0, 503);
        nothing_arrived();
    }

    #[test]
    fn a_password_field_a_pause_or_a_human_stops_long_text_midway() {
        let agent = agent(EDITOR_IN_FRONT);
        after_the_next_key_or_press(|now| now.password_field = true);
        agent.refused(typing(), &["password field", "the first 19 characters"]);
        change(|now| now.password_field = false);

        let owner = agent.owner.clone();
        after_the_next_key_or_press(move |_| drop(owner.update(|s| s.paused = true).unwrap()));
        let (status, message) = agent.act(typing()).unwrap_err();
        assert!(status == 403 && message.contains("paused") && message.contains("the first 19"), "{status} {message}");
        agent.owner.update(|s| s.paused = false).unwrap();

        after_the_next_key_or_press(|now| now.cursor = (900, 900));
        agent.refused(typing(), &["half done", "the first 19 characters"]);
        assert_eq!(received(), ["Editor got \"Twenty characters..\""; 3]);
    }

    #[test]
    fn a_password_field_refuses_keys_and_a_pause_refuses_everything() {
        let agent = agent(EDITOR_IN_FRONT);
        agent.act(json!({"type": "open_app", "app": "Editor"})).unwrap();
        change(|now| now.password_field = true);
        agent.refused(json!({"type": "key", "key": "enter"}), &["password field"]);
        agent.refused(json!({"type": "type", "text": "hi", "app": "Editor"}), &["password field"]);
        change(|now| now.password_field = false);

        agent.owner.update(|s| s.paused = true).unwrap();
        for body in [
            json!({"type": "click", "x": LEFT, "y": 9}),
            json!({"type": "drag", "from": [LEFT, 9], "to": [RIGHT, 9]}),
            json!({"type": "scroll", "x": LEFT, "y": 9, "dy": 1}),
            json!({"type": "move", "x": LEFT, "y": 9}),
            json!({"type": "key", "key": "enter"}),
            json!({"type": "open_app", "app": "Browser"}),
            json!({"type": "wait", "ms": 1}),
        ] {
            assert_eq!(agent.act(body).unwrap_err().0, 403);
        }
        nothing_arrived();
        change(|now| assert_eq!((now.cursor, now.keyboard), ((0, 0), Some(1))));
    }

    #[test]
    fn open_app_starts_an_app_behind_the_owners_unless_they_want_to_see_it() {
        let agent = agent(BROWSER_IN_FRONT);
        let in_front = |name: &str| {
            let now = lock(&DESKTOP);
            now.apps[0].0.is(name) && now.keyboard == Some(now.apps[0].0.pid)
        };
        agent.act(json!({"type": "open_app", "app": "editor"})).unwrap();
        assert!(in_front("Browser"));
        agent.refused(json!({"type": "open_app", "app": "Mail"}), &["no app called", "Mail"]);
        agent.refused(json!({"type": "open_app", "app": "Editor", "name": "Mail"}), &["no app called", "Mail"]);
        for pushy in [false, true] {
            change(|now| {
                now.apps.retain(|(app, _)| !app.is("Mail"));
                (now.installed, now.pushy) = (Some("Mail"), pushy);
            });
            let got = agent.act(json!([{"type": "open_app", "app": "mail"}, {"type": "type", "text": "hi"}])).unwrap();
            assert_eq!(got, ["Mail got \"hi\""]);
            assert!(in_front("Browser"), "the owner works there");
        }
        for name in ["editor", "test.Browser", "Mail"] {
            agent.act(json!({"type": "open_app", "app": name, "front": true})).unwrap();
            assert!(in_front(name));
        }
        change(|now| now.stuck = true);
        agent.refused(json!({"type": "open_app", "app": "Editor", "front": true}), &["did not come to the front"]);
    }

    #[test]
    fn no_app_comes_forward_while_the_owner_types() {
        let agent = agent(EDITOR_IN_FRONT);
        change(|now| (now.installed, now.owner_busy) = (Some("Mail"), true));
        for app in ["Mail", "Browser"] {
            agent.refused(json!({"type": "open_app", "app": app, "front": true}), &["the whole time"]);
        }
        assert_eq!(lock(&DESKTOP).keyboard, Some(1));
        agent.act(json!({"type": "open_app", "app": "Mail"})).unwrap();
        assert_eq!(lock(&DESKTOP).keyboard, Some(1), "it opened behind");
    }

    #[test]
    fn modifiers_are_held_for_one_mouse_action_and_released_even_when_it_fails() {
        let agent = agent(EDITOR_IN_FRONT);
        let got = agent.act(json!([
            {"type": "click", "x": LEFT, "y": 9, "modifiers": ["cmd", "Shift"]},
            {"type": "scroll", "x": LEFT, "y": 9, "dy": 2, "modifiers": ["ctrl"]},
            {"type": "drag", "from": [LEFT, 9], "to": [RIGHT, 9], "modifiers": ["alt"]},
            {"type": "move", "x": LEFT, "y": 9, "modifiers": ["alt"]},
            {"type": "click", "x": LEFT, "y": 9},
        ]));
        let expected = [
            "Meta+Shift+Left press 1",
            "Meta+Shift+Left release 1",
            "Ctrl+scroll 0 2",
            "Alt+Left press 1",
            "Alt+Left release 1",
            "Left press 1",
            "Left release 1",
        ];
        assert_eq!(got.unwrap(), expected.map(|e| format!("Editor got {e}")));

        change(|now| now.broken_button = true);
        let failed = agent.act(json!({"type": "click", "x": LEFT, "y": 9, "modifiers": ["cmd"]})).unwrap_err();
        assert_eq!(failed.0, 500);
        received();
        assert_eq!(agent.act(json!({"type": "key", "key": "a"})).unwrap(), ["Editor got a"]);
    }

    #[test]
    fn a_drag_without_a_name_may_end_in_another_app() {
        let agent = agent(BROWSER_IN_FRONT);
        let got = agent.act(json!({"type": "drag", "from": [LEFT, 9], "to": [RIGHT, 9]})).unwrap();
        assert_eq!(got, ["Browser got Left press 1", "Editor got Left release 1"]);
    }
}

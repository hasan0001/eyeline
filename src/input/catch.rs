//! A step that presses by itself whatever newly appears in an area: a target that jumps, a card that lights up, a "Skip" that is
//! only drawn. An AI needs seconds for each of them, and here it takes a few hundredths of one.
//!
//! It knows nothing of what it presses but what the pictures show and what the app says of the place. So it is quick only with
//! what looks like something that it has pressed before, and it ends whenever anything else happens than was asked for.

use super::{ActError, Asker, Button, By, Care, Do, How, Input, Job, Outcome, Place, Step, desktop, fail, is_bar};
use crate::changes::news::{News, Place as Thing};
use crate::hand::Doing;
use crate::hub::{Hub, Watch};
use crate::orders::is_risky;
use crate::quiet::lookout::{Changed, Lies, Lookout, samples};
use crate::quiet::{Point, Rect};
use std::collections::VecDeque;
use std::sync::atomic::Ordering::SeqCst;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

#[cfg(test)]
mod tests;

/// How long the first picture of the screen may take, and how long when the system has said that it gives none.
const FIRST: Duration = Duration::from_secs(3);
const AGAIN: Duration = Duration::from_millis(600);
const CHECKS: Duration = Duration::from_millis(25);
/// When nothing new has come for so long after a press, the game is over.
const QUIET: Duration = Duration::from_secs(3);
/// So long the app may take to say what lies there. Of something like the ones before it is only asked in passing.
const IN_PASSING: Duration = Duration::from_millis(10);
const PATIENTLY: Duration = Duration::from_millis(500);
/// A browser draws something new at once, and may tell what it is only so much later. So whatever looks unlike all before is
/// asked about once more after that, and whatever was pressed sooner is too, although then it is too late to leave it alone.
const TELLS: Duration = Duration::from_millis(200);
/// What changes this part of the area at once and is still there a moment later is a dialog or the end of a game, unless it is no
/// larger than a card, in points.
const LARGE: f64 = 1.0 / 3.0;
const CARD: f64 = 200.0 * 200.0;
const STAYS: Duration = Duration::from_millis(150);
/// Two things are alike whose sides differ by no more than this, in points or as a part of the larger one, and that have the
/// same shape. Each side may be measured wrong by so much, because what has appeared is known only by squares of the screen.
const ALIKE: (f64, f64) = (26.0, 0.35);
const ROUGHLY: f64 = 10.0;
/// What comes together with something like the ones before, and is so much smaller or a drawing of another shape, only tells of
/// it, such as a counter.
const CRUMB: f64 = 0.25;
/// Whoever had to wait longer than this for the worker looks again whether it is still there.
const LATE: Duration = Duration::from_millis(40);
/// How often it is asked in which window the owner is, while their hands move.
const HANDS: Duration = Duration::from_millis(100);
/// The most things that are looked at together.
const MANY: usize = 40;
/// So much of a name is told.
const NAME: usize = 60;
/// With these somebody agrees, joins, takes or saves something as well. Whoever chooses a button by its name may press them, but
/// here nobody has seen the name.
const UNASKED: &[&str] = &[
    "consent",
    "got it",
    "download",
    "follow",
    "join",
    "register",
    "report",
    "vote",
    "bid",
    "cart",
    "basket",
    "redeem",
    "claim",
    "free trial",
    "upgrade",
    "save",
    "sell",
    "renew",
    "reserve",
];

/// Of the steps that are left: which of them is the next one that presses what comes, and before which one the watching begins.
/// That is the one that brings something about, or the step itself after something that has opened a window or a page.
pub(super) fn comes_next(steps: &[Step]) -> (Option<usize>, Option<usize>) {
    let Some(catch) = steps.iter().position(|step| matches!(step.what, Do::Catch { .. })) else { return (None, None) };
    let before = steps[..catch].iter().rposition(|step| !matches!(step.what, Do::Wait(_)));
    let opens = |step: &Step| matches!(step.what, Do::OpenApp { .. } | Do::Open { .. });
    (Some(catch), Some(before.filter(|before| !opens(&steps[*before])).unwrap_or(catch)))
}

/// The area of the next step, if that is another one that presses what comes. Then the last press before it brings that about.
pub(super) fn follows(steps: &[Step]) -> Option<Rect> {
    match steps.iter().find(|step| !matches!(step.what, Do::Wait(_)))?.what {
        Do::Catch { area, .. } => Some(area),
        _ => None,
    }
}

/// How an area looked at some moment. All that was not there then is new.
pub(super) struct Since {
    began: Instant,
    news: News,
    /// The same, but from the last press on, to see all that has come together.
    beside: News,
}

impl Since {
    fn now(hub: &Hub, area: Rect) -> Since {
        Since { began: Instant::now(), news: hub.changes.news(area), beside: hub.changes.news(area) }
    }
}

/// Watches an area for what appears there, from before the step that brings it about.
pub(super) struct Catching {
    area: Rect,
    news: News,
    beside: News,
    come: Vec<Rect>,
    sight: Sight,
    /// What was not to be pressed. What comes at such a place later is left alone too.
    left: Vec<Rect>,
    /// The thing in question, and since when it is there.
    first: Option<(Rect, Instant)>,
    /// The largest part of what is more than a thing.
    large: Option<Rect>,
}

/// The window in which it happens, and all that would end it.
struct Sight {
    lookout: Lookout,
    /// When the watching began, and when the step itself did. What moved the mouse before that was the step that leads to it.
    began: Instant,
    own: Instant,
    /// Apps that lay over a part of the area from the beginning.
    over: Vec<u32>,
    /// The window takes a press only in front, as most do. What does not is a menu or a panel.
    is_plain: bool,
    asked_hands: Instant,
    /// What was pressed before the page may have told of it, and when to ask once more what lies there.
    again: VecDeque<(Instant, Rect)>,
}

/// What something is, as far as the app says.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Sort {
    /// Words without a control, such as a countdown, a score or a "Skip" that nobody has called a button.
    Words,
    /// It has no name, such as most targets.
    Drawing,
    /// A control with a name.
    Named,
}

/// What it has pressed so far.
#[derive(Default)]
struct Pressed {
    many: u32,
    last: Option<(Instant, Rect)>,
    by: By,
    sizes: Vec<(f64, f64)>,
    /// What they were: the last one of these sorts that was among them.
    sort: Option<Sort>,
    /// The page has said nothing yet of the last one.
    is_untold: bool,
}

impl Pressed {
    /// Whether this looks like something that was pressed before.
    fn knows(&self, thing: &Thing) -> bool {
        self.sizes.iter().any(|size| is_alike(*size, (thing.w, thing.h)))
    }
}

/// One such step while it goes on.
struct Run<'a> {
    input: &'a Input,
    hub: &'a Arc<Hub>,
    jobs: &'a mpsc::Sender<Job>,
    asker: &'a Asker,
    step: &'a Step,
    until: Instant,
    now: Catching,
    pressed: Pressed,
    /// The area of the next step, and how it looked before the last press.
    follows: Option<Rect>,
    since: Option<Since>,
}

/// Why it is over.
enum Over {
    /// The owner has ended it, or nobody waits for it any more.
    Stopped(ActError),
    /// As many as were asked for.
    Enough,
    Quiet,
    Late,
    Large,
    Page(String),
    Window,
    Covered(String),
    Hands,
    Spoken,
    /// This came, which nobody presses unasked, or it was pressed before the app had said what it is, or it is something else than
    /// what came before.
    Risky(String),
    TooLate(String),
    Other(String),
    Silent,
    Blind(String),
    Refused(ActError),
}

impl Over {
    /// What was asked for has happened, and the next step can go on from there. After all else the AI has to look first, also when
    /// that is only the end of a game, because nobody knows what has opened.
    fn is_well(&self) -> bool {
        matches!(self, Over::Enough | Over::Quiet | Over::Late)
    }

    fn says(&self, within: Duration) -> String {
        match self {
            Over::Stopped(e) | Over::Refused(e) => e.message.trim_end_matches('.').into(),
            Over::Enough => "that is as many as you asked for".into(),
            Over::Quiet => format!("nothing new came for {} s", QUIET.as_secs()),
            Over::Late => format!("the {} s were over", within.as_secs_f64()),
            Over::Large => "a large part of the area changed at once, so something opened or ended".into(),
            Over::Page(title) => format!("the window showed another page, {title:?}"),
            Over::Window => "the window closed or moved, or another one opened over it".into(),
            Over::Covered(app) => format!("{app} lay over it"),
            Over::Hands => "the user used the mouse or keyboard there".into(),
            Over::Spoken => "the user began to speak".into(),
            Over::Risky(what) => format!("{what} came, which is not pressed unasked"),
            Over::TooLate(what) => {
                format!("{what} was there, which the app said too late, so it may have been pressed")
            }
            Over::Other(what) => format!("{what} came, which is something else than before, so it was left alone"),
            Over::Silent => "something came of which the app does not say what it is, so it was left alone".into(),
            Over::Blind(why) => format!("the screen gave no picture ({why})"),
        }
    }
}

/// What to do about something that has come.
enum Then {
    /// Press it. `sort` is what it is, if the app has said that, and `is_early` that a page may still say something else.
    Press {
        sort: Option<Sort>,
        is_early: bool,
    },
    Leave,
    /// Look again after this time.
    Look(Duration),
}

impl Input {
    /// Have the screen watched from now on. Returns once it is known how it looks before anything is done.
    pub(super) fn watch(&self, hub: &Arc<Hub>, asker: &Asker) -> Result<Watch, ActError> {
        let (watch, began) = (hub.watch(), Instant::now());
        while !hub.changes.has_looked(CHECKS) {
            self.is_wanted(asker)?;
            let why = hub.capture_error();
            if began.elapsed() >= if why.is_some() { AGAIN } else { FIRST } {
                let why = why.unwrap_or_else(|| "it has not given a picture yet".into());
                let why = why.trim_end_matches('.');
                return fail(503, format!("nothing was done, because nobody can see what comes on the screen: {why}"));
            }
        }
        Ok(watch)
    }

    fn is_wanted(&self, asker: &Asker) -> Result<(), ActError> {
        self.shared.wanted(asker)?;
        self.shared.ended(&self.owner)
    }

    /// Right before the step that brings something about: all that is there now is not new, or all that was there `since` then.
    pub(super) fn begin_to_catch(
        &self,
        hub: &Arc<Hub>,
        step: &Step,
        since: Option<Since>,
        asker: &Asker,
    ) -> Result<Catching, ActError> {
        let Do::Catch { area, .. } = step.what else { return fail(500, "this step presses nothing by itself") };
        let began = Instant::now();
        let go_on = || self.is_wanted(asker).is_ok();
        let lookout = Lookout::over(&self.elements, step.app.as_deref(), &area, &go_on)?;
        self.is_wanted(asker)?;
        let (screen, _) = hub.changes.screen().ok_or_else(|| ActError::new(503, "the screen gave no picture"))?;
        let seen = Rect { x: screen.x.into(), y: screen.y.into(), w: screen.width.into(), h: screen.height.into() };
        let name = &lookout.target.app.name;
        let unseen = |why: String| {
            let why = format!(
                "STOPPED: nobody can see what comes in that area of {name}, so nothing is pressed there: {why}"
            );
            ActError { look: true, ..ActError::new(409, why) }
        };
        if !samples(&area).any(|at| seen.has(at)) {
            return Err(unseen("it is not on the screen that is watched".into()));
        }
        let there: Vec<_> = samples(&area).map(|(x, y)| desktop::at(x, y).ok()).collect();
        let is_over = |app: &crate::apps::App| app.pid != lookout.target.app.pid && !is_bar(app);
        let over: Vec<_> = there.iter().flatten().map(|there| &there.app).filter(|app| is_over(app)).collect();
        if over.len() == there.len() {
            return Err(unseen(format!("{} lies over it. open_app with front brings {name} forward", over[0].name)));
        }
        let is_plain = there.iter().flatten().any(|there| !is_over(&there.app) && there.needs_front);
        let over = over.iter().map(|app| app.pid).collect();
        let Since { began, news, beside } = since.unwrap_or_else(|| Since { began, ..Since::now(hub, area) });
        let again = VecDeque::new();
        let sight = Sight { over, is_plain, began, own: began, asked_hands: began, again, lookout };
        Ok(Catching { area, news, beside, come: Vec::new(), sight, left: Vec::new(), first: None, large: None })
    }

    /// Press what comes until it is over, and tell how that went. The worker is taken only for each single press, so the owner's
    /// own orders go in between. If another area `follows`, this also gives how that looked before the last press.
    pub(super) fn catch(
        &self,
        (hub, jobs): (&Arc<Hub>, &mpsc::Sender<Job>),
        step: &Step,
        mut now: Catching,
        follows: Option<Rect>,
        asker: &Asker,
    ) -> Result<(Outcome, Option<Since>), ActError> {
        let Do::Catch { times, within, seen, .. } = step.what else {
            return fail(500, "this step presses nothing by itself");
        };
        for went in self.hand.went(asker.who(), now.sight.began).iter().filter(|went| went.doing == Doing::Click) {
            now.news.pressed_at(went.at);
            now.beside.pressed_at(went.at);
        }
        let began = Instant::now();
        now.sight.own = began;
        let (until, pressed, since) = (began + within, Pressed::default(), None);
        let mut run = Run { input: self, hub, jobs, asker, step, until, now, pressed, follows, since };
        let over = self.alone(asker, || {
            self.shared.catching.fetch_add(1, SeqCst);
            let over = loop {
                if run.pressed.many >= times {
                    break Over::Enough;
                }
                if let Err(over) = run.next() {
                    break over;
                }
            };
            let over = if over.is_well() { run.looks_back().err().unwrap_or(over) } else { over };
            self.shared.catching.fetch_sub(1, SeqCst);
            over
        })?;
        if asker.is_an_answer() {
            // Nobody can do again what was pressed as it came.
            self.shared.record.spoil();
        }
        self.shared.scenes.waited(&asker.session);
        let Pressed { many, last, by, .. } = run.pressed;
        let says = match last {
            None if matches!(over, Over::Late) => {
                let within = within.as_secs_f64();
                format!(
                    "Nothing was pressed: nothing new came in {within} s, or it was greyed out. What was there before is not new, so click that itself."
                )
            }
            None => format!("Nothing was pressed: {}.", over.says(within)),
            Some((when, last)) => {
                let (time, (x, y)) = ((when - began).as_secs_f64(), seen.pixel(last.middle()));
                let each = if many > 1 { format!(", one each {:.2} s", time / f64::from(many)) } else { String::new() };
                format!(
                    "{many} pressed in {time:.1} s{each}; then {}. The last one was at {x}, {y}.",
                    over.says(within)
                )
            }
        };
        match over {
            Over::Stopped(e) => Err(e),
            Over::Refused(e) if many == 0 => Err(e),
            over if many > 0 && over.is_well() => {
                // When fewer came than were asked for, nobody knows whether that was all.
                let how = if matches!(over, Over::Enough) { How::Done } else { How::Sent };
                Ok((Outcome { says: Some(says), ..Outcome::of(by, how) }, run.since))
            }
            _ => Err(ActError { look: true, ..ActError::new(409, format!("STOPPED: {says}")) }),
        }
    }
}

impl Run<'_> {
    /// Wait for the next thing, and press it if it is one to be pressed.
    fn next(&mut self) -> Result<(), Over> {
        let (input, hub, asker) = (self.input, self.hub, self.asker);
        let quiet = self.pressed.last.map(|(when, _)| when + QUIET);
        let due = quiet.map_or(self.until, |quiet| quiet.min(self.until));
        // What came at the last moment is still asked about. But something that cannot be pressed yet may never be.
        let now = Instant::now();
        if now >= self.until || quiet.is_some_and(|quiet| now >= quiet + PATIENTLY) {
            return Err(if now >= self.until { Over::Late } else { Over::Quiet });
        }
        let (sight, pressed) = (&mut self.now.sight, &self.pressed);
        sight.goes_on(input, hub, asker, pressed)?;
        let found = self.now.news.next(due, || sight.goes_on(input, hub, asker, pressed))?;
        let Some(thing) = found else { return Err(if due == self.until { Over::Late } else { Over::Quiet }) };
        match self.now.judge(&thing, pressed)? {
            Then::Leave => self.now.leave(&thing),
            Then::Look(time) => input.shared.doze(time.min(CHECKS), asker),
            Then::Press { sort, is_early } => {
                // The app may have taken long to answer.
                self.now.sight.goes_on(input, hub, asker, pressed)?;
                self.press(&thing, sort, is_early)?;
            }
        }
        Ok(())
    }

    fn press(&mut self, thing: &Thing, sort: Option<Sort>, is_early: bool) -> Result<(), Over> {
        let (input, asker, now) = (self.input, self.asker, &mut self.now);
        let asked = Instant::now();
        input.take_turn(asker, true).map_err(|e| input.why(e, asker))?;
        if asked.elapsed() > LATE {
            input.shared.busy.store(false, SeqCst);
            return Ok(());
        }
        // Before it goes out, because the thing may be gone right after it.
        now.news.pressed(thing);
        if self.pressed.knows(thing) {
            now.leave_crumbs(thing, self.pressed.sort);
        }
        (now.beside, now.come) = (self.hub.changes.news(now.area), Vec::new());
        now.beside.pressed(thing);
        self.since = self.follows.map(|area| Since::now(self.hub, area));
        (now.first, now.large) = (None, None);
        let target = &now.sight.lookout.target;
        let press = Step {
            window: Some(target.window),
            app: Some(target.app.bundle_id.clone().unwrap_or_else(|| target.app.name.clone())),
            modifiers: Vec::new(),
            mode: self.step.mode,
            what: Do::Click { at: Place::At((thing.x, thing.y)), button: Button::Left, count: 1 },
        };
        let care = Care { check: false, catches: Some(now.sight.own), ..Care::default() };
        let done = input.submit(self.jobs, vec![press], Asker { care, ..asker.clone() });
        let done = done.map_err(|e| input.why(e, asker))?;
        let (pressed, when) = (&mut self.pressed, Instant::now());
        if is_early {
            now.sight.again.push_back((when + TELLS, place(thing)));
        }
        if pressed.sort == Some(Sort::Words) && sort > pressed.sort {
            // What was only said until now, such as a countdown, was none of the things to be pressed.
            (pressed.many, pressed.sizes) = (0, Vec::new());
        }
        pressed.by = done.first().map_or(pressed.by, |done| done.by);
        pressed.many += 1;
        pressed.last = Some((when, place(thing)));
        pressed.sizes.push((thing.w, thing.h));
        pressed.sort = pressed.sort.max(sort);
        pressed.is_untold = sort.is_none_or(|sort| sort == Sort::Drawing);
        Ok(())
    }

    /// Before it counts as done: a page may only now have told of something that was pressed as a drawing. What has come there
    /// since the last press was not pressed.
    fn looks_back(&mut self) -> Result<(), Over> {
        let Some((when, last)) = self.pressed.last else { return Ok(()) };
        let (now, began) = (&mut self.now, Instant::now());
        if self.pressed.is_untold && when.elapsed() >= TELLS && now.sight.lookout.target.kind.is_web() {
            now.sight.again.push_back((began, last));
        }
        while now.sight.is_owed() && began.elapsed() < TELLS + PATIENTLY {
            self.input.is_wanted(self.asker).map_err(Over::Stopped)?;
            now.gather();
            let late = now.sight.lookout.late();
            let mut pressed = late.iter().filter(|(at, _)| !now.come.iter().any(|new| new.has(*at)));
            if let Some(what) = pressed.find_map(|(_, lies)| risky(lies)) {
                return Err(Over::TooLate(what));
            }
            self.input.shared.doze(CHECKS / 5, self.asker);
        }
        Ok(())
    }
}

impl Input {
    /// Why a press was not carried out.
    fn why(&self, e: ActError, asker: &Asker) -> Over {
        match self.is_wanted(asker) {
            Err(stopped) => Over::Stopped(stopped),
            Ok(()) if e.later && !asker.is_background() => Over::Hands,
            Ok(()) => Over::Refused(e),
        }
    }
}

impl Sight {
    /// Whether it still is what was asked for: nobody has stopped it, the owner does not speak or work there, and the window is the
    /// same as before.
    fn goes_on(&mut self, input: &Input, hub: &Hub, asker: &Asker, pressed: &Pressed) -> Result<(), Over> {
        input.is_wanted(asker).map_err(Over::Stopped)?;
        // What goes on in the background is not what they speak about.
        if asker.is_an_answer() && hub.changes.speaks_since(self.began) {
            return Err(Over::Spoken);
        }
        if let Some(why) = hub.capture_error() {
            return Err(Over::Blind(why));
        }
        if let Some(changed) = self.lookout.changed() {
            return Err(changed.into());
        }
        self.asks_again();
        if let Some(what) = self.lookout.late().iter().find_map(|(_, lies)| risky(lies)) {
            return Err(Over::TooLate(what));
        }
        // The real mouse moves for the agent too, and then the worker tells their hands apart before each press.
        let is_own = pressed.by == By::Mouse && pressed.many > 0;
        if !is_own && self.asked_hands.elapsed() >= HANDS && desktop::hands_off() < self.own.elapsed() {
            self.asked_hands = Instant::now();
            if self.lookout.is_the_owners() {
                return Err(Over::Hands);
            }
        }
        Ok(())
    }

    /// Have the page asked once more about what was pressed before it may have told of it. Nobody waits for that.
    fn asks_again(&mut self) {
        while let Some((_, thing)) = self.again.pop_front_if(|(due, _)| *due <= Instant::now()) {
            self.lookout.ask_again(thing.middle(), &thing);
        }
    }

    fn is_owed(&mut self) -> bool {
        self.asks_again();
        !self.again.is_empty() || self.lookout.is_owed()
    }

    /// Whether something of another app lies here. That is no reason to stop if it lay there before.
    fn is_covered(&self, at: Point) -> Result<bool, Over> {
        let Ok(there) = desktop::at(at.0, at.1) else { return Ok(false) };
        match there.app.pid == self.lookout.target.app.pid {
            _ if is_bar(&there.app) => Ok(false),
            true if self.is_plain && !there.needs_front => Err(Over::Window),
            true => Ok(false),
            false if self.over.contains(&there.app.pid) => Ok(true),
            false => Err(Over::Covered(there.app.name)),
        }
    }
}

impl From<Changed> for Over {
    fn from(changed: Changed) -> Over {
        match changed {
            Changed::Window => Over::Window,
            Changed::Page(title) => Over::Page(title),
        }
    }
}

impl Catching {
    /// What to do about this.
    fn judge(&mut self, thing: &Thing, pressed: &Pressed) -> Result<Then, Over> {
        let (own, at) = (place(thing), (thing.x, thing.y));
        let is_known = pressed.knows(thing);
        if !is_known && self.left.iter().any(|left| left.has(at) && is_alike(size(left), size(&own))) {
            return Ok(Then::Leave);
        }
        let since = self.first.filter(|(first, _)| is_same(first, &own)).map_or(thing.at, |(_, since)| since);
        self.first = Some((own, since));
        self.gather();
        if self.large.is_some_and(|large| !is_same(&large, &own)) {
            // That was a flash.
            (self.large, self.come) = (None, vec![own]);
        }
        if self.changed() > (area(&self.area) * LARGE).max(CARD) {
            self.large = Some(own);
            let time = STAYS.saturating_sub(since.elapsed());
            return if time.is_zero() { Err(Over::Large) } else { Ok(Then::Look(time)) };
        }
        if self.sight.is_covered(at)? {
            return Ok(Then::Leave);
        }
        let lookout = &mut self.sight.lookout;
        let is_web = lookout.target.kind.is_web();
        // In a page a drawing says nothing. In a window of its own everything does, sooner or later.
        let is_enough = |lies: &Option<Lies>| is_web || lies.as_ref().is_some_and(|lies| lies.is_sure);
        let mut lies = lookout.lies(at, &own, if is_known { IN_PASSING } else { PATIENTLY })?;
        if is_known && !is_enough(&lies) {
            lies = lookout.lies(at, &own, PATIENTLY)?;
        }
        if !is_enough(&lies) {
            return Err(Over::Silent);
        }
        let lies = lies.unwrap_or_default();
        if let Some(what) = risky(&lies) {
            return Err(Over::Risky(what));
        }
        let is_early = (is_web || lies.is_page) && since.elapsed() < TELLS;
        if !is_known && is_early {
            return Ok(Then::Look(TELLS.saturating_sub(since.elapsed())));
        }
        let sort = match (lies.role, &lies.words) {
            (_, None) => Sort::Drawing,
            (Some(_), Some(_)) => Sort::Named,
            (None, Some(_)) => Sort::Words,
        };
        match (pressed.sort, sort) {
            (Some(Sort::Drawing), Sort::Named) => {
                return Err(Over::Other(called(lies.role, &lies.words.unwrap_or_default())));
            }
            // Such as a score that is counted up.
            (Some(Sort::Drawing | Sort::Named), Sort::Words) => return Ok(Then::Leave),
            _ => {}
        }
        // It may still become ready.
        let sort = lies.has_answered.then_some(sort);
        Ok(if lies.is_greyed_out { Then::Look(CHECKS) } else { Then::Press { sort, is_early } })
    }

    /// How much of the area has changed since the last press. Several things that are alike are cards that light up together and
    /// no dialog, so all of them count as one.
    fn changed(&self) -> f64 {
        let is_first = |(i, one): &(usize, &Rect)| !self.come[..*i].iter().any(|was| is_alike(size(was), size(one)));
        self.come.iter().enumerate().filter(is_first).map(|(_, one)| area(one)).sum()
    }

    /// All that has come since the last press.
    fn gather(&mut self) {
        for _ in 0..MANY {
            let Ok(Some(one)) = self.beside.next(Instant::now(), || Ok::<_, ()>(())) else { break };
            self.beside.pressed(&one);
            let own = place(&one);
            if !self.come.iter().any(|known| is_same(known, &own)) {
                self.come.push(own);
            }
        }
    }

    /// What came together with something like the ones before and is so much smaller only tells of it. So does a drawing of another
    /// shape, but where the app tells names it is asked about each of them.
    fn leave_crumbs(&mut self, thing: &Thing, sort: Option<Sort>) {
        let is_crumb = |one: &Thing| {
            let is_other = sort != Some(Sort::Named) && !is_shaped_alike((one.w, one.h), (thing.w, thing.h));
            one.w * one.h <= thing.w * thing.h * CRUMB || is_other
        };
        for _ in 0..MANY {
            match self.news.next(Instant::now(), || Ok::<_, ()>(())) {
                Ok(Some(one)) if is_crumb(&one) => self.leave(&one),
                _ => break,
            }
        }
    }

    fn leave(&mut self, thing: &Thing) {
        self.news.pressed(thing);
        self.left.push(place(thing));
    }
}

/// About where it lies: it is pressed in its middle, or as near to that as it can be seen.
fn place(thing: &Thing) -> Rect {
    Rect { x: thing.x - thing.w / 2.0, y: thing.y - thing.h / 2.0, w: thing.w, h: thing.h }
}

fn size(place: &Rect) -> (f64, f64) {
    (place.w, place.h)
}

fn area(place: &Rect) -> f64 {
    place.w * place.h
}

fn is_alike(a: (f64, f64), b: (f64, f64)) -> bool {
    let is_near = |a: f64, b: f64| (a - b).abs() <= ALIKE.0.max(a.max(b) * ALIKE.1);
    is_near(a.0, b.0) && is_near(a.1, b.1) && is_shaped_alike(a, b)
}

/// Whether both may be equally wide for their height. A flat button is not like a round target, even if its sides are.
fn is_shaped_alike(a: (f64, f64), b: (f64, f64)) -> bool {
    let flat = |(w, h): (f64, f64)| ((w - ROUGHLY) / (h + ROUGHLY), (w + ROUGHLY) / (h - ROUGHLY).max(1.0));
    let (a, b) = (flat(a), flat(b));
    a.0 <= b.1 && b.0 <= a.1
}

fn is_same(a: &Rect, b: &Rect) -> bool {
    area(&a.within(b)) * 2.0 >= area(a).max(area(b))
}

/// What lies there that nobody presses unasked: it sends, buys, deletes, agrees and the like, or a price stands on it.
fn risky(lies: &Lies) -> Option<String> {
    let is_price = |name: &str| name.contains(['$', '€', '£', '¥']) && name.contains(|c: char| c.is_ascii_digit());
    let is_unasked = |name: &str| {
        let name = name.to_lowercase();
        let words: Vec<_> = name.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).collect();
        let name = format!(" {} ", words.join(" "));
        UNASKED.iter().any(|word| name.contains(&format!(" {word} ")))
    };
    let is_bad = |name: &&String| is_risky(name) || is_unasked(name) || (lies.role.is_some() && is_price(name));
    lies.names.iter().find(is_bad).map(|name| called(lies.role, name))
}

fn called(role: Option<&str>, name: &str) -> String {
    let mut short: String = name.chars().take(NAME).collect();
    if short.len() < name.len() {
        short += "...";
    }
    format!("{} {short:?}", role.map_or("the words".into(), |role| format!("a {role}")))
}

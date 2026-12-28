//! Acting in an app without the owner's mouse and keyboard: the app may be covered or in the background, the pointer
//! stays where it is, and the app in front stays in front.
//!
//! Each action tries the ways that the kind of app is known to take, the surest first: what Accessibility offers for
//! the control itself, then the app's own menu, then an event sent to that app alone. Whatever none of them can do
//! needs the real mouse, and is given back untouched for that. Once anything was sent, no other way is tried: an
//! action that seems to have failed may have happened all the same.

#[cfg(target_os = "macos")]
#[cfg_attr(test, allow(dead_code))]
pub mod ax;
#[cfg(target_os = "macos")]
#[cfg_attr(test, allow(dead_code))]
pub mod mac;
#[cfg(all(target_os = "macos", not(test)))]
pub use mac as desk;
#[cfg(windows)]
#[cfg_attr(test, allow(dead_code))]
pub mod windows;
#[cfg(all(windows, not(test)))]
pub use self::windows as desk;
mod areas;
#[cfg(any(target_os = "linux", test))]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod atspi;
#[cfg(target_os = "linux")]
#[cfg_attr(test, allow(dead_code))]
pub mod linux;
#[cfg(all(target_os = "linux", not(test)))]
pub use linux as desk;
/// Tests act in windows that a test can also change by hand.
#[cfg(test)]
#[path = "quiet/fake.rs"]
pub mod desk;
pub mod elements;
#[cfg(any(not(target_os = "macos"), test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod engine;
pub mod lookout;
pub mod menu;
#[cfg(test)]
mod tests;
mod trees;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod uia;

use crate::apps::App;
use crate::hand::{Called, Doing, Hand};
use crate::input::{ActError, BAR, Button, By, Do, How, Modifier, Place, STILL, Step, desktop, is_bar, running};
use desk::{Node, Value};
use elements::{Elements, Listed};
use std::cell::Cell;
use std::path::Path;
use std::sync::Arc;
use std::thread::sleep;
use std::time::{Duration, Instant};

pub type Point = (f64, f64);

/// How far up from the place of a click its control may be: the words on a button lie inside it.
const CLIMB: usize = 6;
/// How long a control may take to show that it was used, and how often it is asked.
const SHOWS: Duration = Duration::from_millis(160);
const ASK_AGAIN: Duration = Duration::from_millis(20);
/// Between two looks for something that still has to appear.
const APPEARS: Duration = Duration::from_millis(60);
/// Between two keys sent to an app. Web pages lose some that come faster.
const KEY_GAP: Duration = Duration::from_millis(8);
/// So long a browser gets to complete an address, before that is taken back.
pub const COMPLETES: Duration = Duration::from_millis(80);
/// A control no larger than this has no places of its own: whoever clicks in it means all of it.
const SMALL: f64 = 64.0;

/// A place on the desktop, in points from the top left of the main display.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub fn has(&self, (x, y): Point) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }

    pub fn middle(&self) -> Point {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }

    /// The same place, give or take the rounding of window sizes.
    pub fn is_near(&self, other: &Rect) -> bool {
        let sides = |r: &Rect| [r.x, r.y, r.w, r.h];
        sides(self).iter().zip(sides(other)).all(|(a, b)| (a - b).abs() < 2.0)
    }

    pub fn within(&self, other: &Rect) -> Rect {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        let (right, bottom) = ((self.x + self.w).min(other.x + other.w), (self.y + self.h).min(other.y + other.h));
        Rect { x, y, w: (right - x).max(0.0), h: (bottom - y).max(0.0) }
    }

    pub fn is_empty(&self) -> bool {
        self.w < 1.0 || self.h < 1.0
    }

    /// The same with this much more on every side.
    pub fn wider(&self, (across, down): Point) -> Rect {
        Rect { x: self.x - across, y: self.y - down, w: self.w + 2.0 * across, h: self.h + 2.0 * down }
    }

    /// Both of them, and what lies between.
    pub fn and(&self, other: &Rect) -> Rect {
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        let (right, bottom) = ((self.x + self.w).max(other.x + other.w), (self.y + self.h).max(other.y + other.h));
        Rect { x, y, w: right - x, h: bottom - y }
    }
}

/// What an app says about one of its controls.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    pub role: String,
    pub subrole: String,
    pub label: String,
    pub value: Option<String>,
    pub enabled: bool,
    pub focused: bool,
    pub selected: bool,
    pub frame: Rect,
}

impl Facts {
    pub fn is_text(&self) -> bool {
        matches!(self.role.as_str(), "AXTextField" | "AXTextArea" | "AXComboBox" | "AXSearchField")
    }

    /// A box that shows one of several choices and opens to give another one.
    pub fn is_box(&self) -> bool {
        self.role == "AXPopUpButton"
    }

    pub fn is_secret(&self) -> bool {
        self.subrole == "AXSecureTextField"
    }

    /// The field of a browser in which its addresses stand.
    pub fn is_address(&self) -> bool {
        let label = self.label.to_lowercase();
        self.is_text() && ["address", "smart search", "search or type"].iter().any(|says| label.contains(says))
    }

    fn called(&self) -> String {
        if self.label.trim().is_empty() { "the control there".into() } else { format!("{:?}", self.label.trim()) }
    }
}

/// What a step needs a control for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wants {
    Any,
    /// Something that takes a text.
    Text,
}

/// Why something that was asked of a control did not work.
#[derive(Clone, Debug, PartialEq)]
pub enum Fault {
    /// The control is no longer there.
    Gone,
    /// The app did not answer in time, so it may have happened all the same.
    Perhaps,
    /// It was refused, and nothing happened.
    No(String),
}

/// How an app takes what is sent to it in the background.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Native,
    Safari,
    /// Chrome and its relatives, and the apps built with Electron. From version 157 on they take a click that is
    /// sent to a window in the background.
    Chromium {
        takes_clicks: bool,
        electron: bool,
    },
    /// Draws its own controls and says nothing about them, like After Effects.
    Canvas,
}

impl Kind {
    pub fn is_web(self) -> bool {
        matches!(self, Kind::Safari | Kind::Chromium { .. })
    }
}

/// The window that an action is meant for.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub app: App,
    pub window: i64,
    pub frame: Rect,
    pub kind: Kind,
}

/// A place in a window, and the control there if it is known.
#[derive(Clone)]
pub struct Spot {
    pub target: Target,
    pub at: Point,
    pub node: Option<Node>,
    /// What the control is called in the list that it was chosen from.
    pub called: Option<Called>,
}

/// Why an action was not carried out in the background. Nothing was sent.
#[derive(Debug)]
pub enum No {
    /// Only the real mouse or keyboard can do it, for this reason.
    NeedsFront(String),
    Refused(ActError),
}

impl From<ActError> for No {
    fn from(e: ActError) -> No {
        No::Refused(e)
    }
}

impl From<No> for ActError {
    fn from(no: No) -> ActError {
        match no {
            No::NeedsFront(why) => ActError::new(409, why),
            No::Refused(e) => e,
        }
    }
}

fn needs_front<T>(why: impl Into<String>) -> Result<T, No> {
    Err(No::NeedsFront(why.into()))
}

fn refuse<T>(why: impl Into<String>) -> Result<T, No> {
    Err(No::Refused(ActError::new(409, why)))
}

/// How much of an app an action may use beside its owner.
#[derive(Clone, Copy, PartialEq)]
enum Room {
    /// The owner is in another app.
    Free,
    /// They are in another window of this app. Its menus, its keyboard and what has the focus are theirs.
    Beside,
}

/// What has to stop an action before every single part of it, and the wait for the owner's hands.
pub trait Stops {
    fn check(&self) -> Result<(), ActError>;
    /// Return once the owner has not touched the mouse or keyboard for a moment.
    fn still(&mut self) -> Result<(), ActError>;
    /// Something is about to be done in this app. Refused while another task has it.
    fn uses(&mut self, _app: &App) -> Result<(), ActError> {
        Ok(())
    }
    /// From here on something goes out, so the step may not begin anew.
    fn goes_out(&self) {}
}

/// What was done, and in which app.
pub struct Done {
    pub how: How,
    pub app: App,
}

/// Something that shows whether an app still has its keyboard in the same field.
pub type Mark = Node;

pub fn mark(app: &App) -> Option<Mark> {
    desk::focused(app.pid)
}

/// About where the keys of an app go.
pub fn keys_at(app: &App) -> Point {
    let field = desk::focused(app.pid).and_then(|field| field.frame());
    field.or_else(|| desk::key_window(app.pid)).unwrap_or_default().middle()
}

/// Before real keys go to an app that is in front now: give its keyboard to the field that an action in the background
/// chose there. False if the field does not take it.
pub fn take_keys(app: &App) -> bool {
    desk::settle(app.pid)
}

/// The real mouse clicks somewhere, and that is where the keys go from now on.
pub fn forget_field() {
    desk::forget();
}

/// What has the keyboard of this app, if the app says so.
pub fn focused(app: &App) -> Option<Facts> {
    desk::focused(app.pid)?.facts().ok()
}

/// The key that goes with letters for commands such as Copy.
pub fn command() -> Modifier {
    desk::command()
}

/// What the window in which this app works is called, once it has one.
pub fn title(app: &App) -> Option<String> {
    let window = desk::window_of(&target(app, None).ok()?)?;
    Some(window.facts().ok()?.label)
}

/// Whether the keyboard of this app is in a box of choices on a page that is closed. Letters choose there, and Return does
/// not: it sends the whole form, however little of it is filled in.
pub fn is_in_closed_box(app: &App) -> bool {
    desk::focused(app.pid).is_some_and(|node| {
        node.facts().is_ok_and(|facts| facts.is_box()) && desk::kind(app).is_web() && is_closed(&node, app.pid)
    })
}

/// Whether the list of this box does not show.
fn is_closed(node: &Node, pid: u32) -> bool {
    !desk::is_open_box(node) && desk::open_menu(pid).is_none()
}

/// Where the window with this number is now.
pub fn window_frame(window: i64) -> Option<Rect> {
    desk::window_frame(window)
}

/// What somebody who wants to do a step again has to know of the control that it went to.
#[derive(Default)]
pub struct About {
    pub called: Option<Called>,
    /// Return in it searches or opens an address, and nothing else.
    pub is_search: bool,
    pub is_secret: bool,
}

/// Marks that say nothing, however many of them stand in a name.
const SAYS_NOTHING: &str = "\"\u{201c}\u{201d}\u{201e}\u{2018}\u{201a}.\u{2026},:;!?()[]{}";
/// With one of these it is another name: "Volume" is neither "Volume +" nor "Volume -".
const SAYS_MORE: &str = "+-#%$\u{20ac}\u{a3}\u{a5}";
const DASHES: [char; 6] = ['\u{2010}', '\u{2011}', '\u{2012}', '\u{2013}', '\u{2014}', '\u{2212}'];

/// Whether a control is called just so. How it is written says nothing, and any other sign may be missing on one side, such as
/// the arrow behind "Next". But "Price \u{25b2}" is not "Price \u{25bc}", and in a name without letters every sign counts.
fn is_called(label: &str, name: &str) -> bool {
    let small = |text: &str| text.trim().to_lowercase().replace(DASHES, "-").replace(['\'', '\u{2019}'], "");
    let (label, name) = (small(label), small(name));
    // The words, and between them the signs that say more.
    let parts = |text: &str| -> Vec<String> {
        let is_letter = |letter: Option<char>| letter.is_some_and(char::is_alphabetic);
        let (mut parts, mut is_in_word) = (Vec::<String>::new(), false);
        for (at, sign) in text.char_indices() {
            // Between two words a dash says nothing: "Skip-ad".
            let joins = || {
                let (before, after) = (text[..at].trim_end(), text[at + sign.len_utf8()..].trim_start());
                sign == '-' && is_letter(before.chars().next_back()) && is_letter(after.chars().next())
            };
            match parts.last_mut() {
                Some(word) if is_in_word && sign.is_alphanumeric() => word.push(sign),
                _ if sign.is_alphanumeric() || (SAYS_MORE.contains(sign) && !joins()) => parts.push(sign.into()),
                _ => {}
            }
            is_in_word = sign.is_alphanumeric();
        }
        parts
    };
    let others = |text: &str| -> String {
        let says_other = |c: &char| {
            !c.is_alphanumeric() && !c.is_whitespace() && !SAYS_NOTHING.contains(*c) && !SAYS_MORE.contains(*c)
        };
        text.chars().filter(says_other).collect()
    };
    let (own, asked) = (others(&label), others(&name));
    let is_like = || parts(&label) == parts(&name) && (own == asked || own.is_empty() || asked.is_empty());
    label == name || (name.contains(char::is_alphabetic) && is_like())
}

/// Wait until what this step names is there and can be used, but no longer than `time`, or without one look only once. Gives the
/// step with the number of that control, so that nobody has to look for it a second time, and how long it was waited for: not at
/// all if it was there. `doze` sleeps, and ends the wait with an error when nobody wants it any more.
///
/// Only the whole name counts, because what stands there until then often has a part of it, such as "Skip intro".
pub fn comes(
    elements: &Elements,
    step: &Step,
    time: Option<Duration>,
    doze: impl Fn(Duration) -> Result<(), ActError>,
) -> Result<(Step, Duration), ActError> {
    let Some(Place::Named { name, role, came: None, .. }) = step.place() else {
        return Ok((step.clone(), Duration::ZERO));
    };
    let is_text = matches!(step.what, Do::Type { .. });
    let kind = role.as_deref().and_then(elements::kind_of);
    // The owner may go elsewhere meanwhile, where something can be called the same.
    let front = if step.app.is_none() { Some(desktop::keyboard_target().or_else(refuse)?) } else { None };
    let (began, mut waited, mut stood) = (Instant::now(), Duration::ZERO, None);
    loop {
        let looked = Instant::now();
        let app = front.clone().map_or_else(|| running(step.app.as_deref().unwrap_or_default()), Ok)?;
        let window = target(&allowed(app)?, None).map_err(ActError::from);
        if let Ok(window) = &window {
            elements.trees.page(window, &|| doze(Duration::ZERO).is_ok());
            doze(Duration::ZERO)?;
        }
        let seen = window.and_then(|window| {
            let all = elements.list(&window, false).map_err(|e| ActError::new(409, e))?;
            Ok((window, all))
        });
        let all = seen.as_ref().map_or(&[][..], |(_, all)| all);
        let takes = |one: &&Listed| !is_text || ["field", "combobox", "menu"].contains(&one.role);
        let same: Vec<_> = all.iter().filter(|one| is_called(&one.label, name)).filter(takes).collect();
        let is_over = time.is_some_and(|time| began.elapsed() >= time);
        let stood = stood.get_or_insert_with(|| same.iter().map(|one| one.id).collect::<Vec<_>>());
        // An AI that has not seen it guesses its kind. But what has stood there all the time and is of another kind is not what was
        // to come.
        let may_be = |one: &Listed| is_text || is_over || !stood.contains(&one.id);
        let meant = or_all(&same, |one| kind.is_none_or(|kind| kind == one.role), may_be);
        let meant = or_all(&meant, |one| one.label.trim().to_lowercase() == name.trim().to_lowercase(), |_| true);
        match &meant[..] {
            [one] if one.enabled => return Ok((step.clone().found(Some(one.id)), waited)),
            [_, _, ..] => {
                let (many, some) = (meant.len(), meant.iter().take(6).map(|one| line(one)).collect::<Vec<_>>());
                let why = format!("{many} controls match {name:?}; name one by its number: {}", some.join(", "));
                return Err(ActError::new(409, why));
            }
            _ => {}
        }
        let Some(time) = time else {
            return Err(ActError { comes: true, ..ActError::new(409, format!("{name:?} is not there yet")) });
        };
        if is_over {
            let wants = if is_text { Wants::Text } else { Wants::Any };
            let missing = match (&seen, meant.first()) {
                (Ok((window, _)), Some(one)) => Some(stopped(window, format!("shows {} greyed out", line(one)))),
                (Ok((window, all)), None) => missing(elements, window, all, (name, role.as_deref()), wants),
                (Err(e), _) => Some(ActError { look: e.look, ..ActError::new(e.status, e.message.clone()) }),
            };
            // Without an error it has come just now.
            if let Some(e) = missing {
                let (why, seconds) = (e.message.trim_end_matches('.'), (time.as_secs_f64() * 10.0).round() / 10.0);
                return Err(ActError { message: format!("{why}. It stayed so for {seconds} s."), ..e });
            }
        }
        // An app that takes long to tell what it shows is asked for half of the time at most.
        doze(APPEARS.max(looked.elapsed()).min(time.saturating_sub(began.elapsed())))?;
        waited = began.elapsed();
    }
}

/// Those that fit, or without any the ones that may be meant all the same.
fn or_all<'a>(all: &[&'a Listed], fits: impl Fn(&Listed) -> bool, may_be: impl Fn(&Listed) -> bool) -> Vec<&'a Listed> {
    let some: Vec<_> = all.iter().copied().filter(|one| fits(one)).collect();
    if some.is_empty() { all.iter().copied().filter(|one| may_be(one)).collect() } else { some }
}

/// What a window shows that has no control of this name: one that has more in its name, or else all there is.
fn missing(
    elements: &Elements,
    target: &Target,
    all: &[Listed],
    (name, role): (&str, Option<&str>),
    wants: Wants,
) -> Option<ActError> {
    let part = name.trim().to_lowercase();
    let near: Vec<_> = all.iter().filter(|one| one.label.to_lowercase().contains(&part)).take(6).map(line).collect();
    if near.is_empty() {
        return elements.named(target, name, role, wants).err();
    }
    let what = if wants == Wants::Text { "shows no field called" } else { elements::ABSENT };
    Some(stopped(target, format!("{what} {name:?}, but {}", near.join(", "))))
}

/// The AI goes on from what is there now, as for a name that is missing.
fn stopped(target: &Target, why: String) -> ActError {
    ActError { look: true, ..ActError::new(409, format!("STOPPED: {} {why}", target.app.name)) }
}

fn line(one: &Listed) -> String {
    format!("{} {} {:?}", one.id, one.role, one.label)
}

fn names_a_search(label: &str) -> bool {
    let label = label.to_lowercase();
    ["search", "address", "find"].iter().any(|word| label.contains(word))
}

pub struct Quiet {
    pub hand: Arc<Hand>,
    pub elements: Arc<Elements>,
    menus: menu::Menus,
    /// What the last place that was looked up is called, for whoever notes what was done.
    pub called: Cell<Option<Called>>,
    /// And where it lies, if it was found by its name or number.
    pub found: Cell<Option<Point>>,
    /// The click in hand is there for the text that comes after it.
    pub leads: bool,
    /// What a step names may take so long to appear, because the step before has only just opened it.
    pub appears: Duration,
    /// The app was just asked what lies at the place of the click in hand, and in which window. Nobody asks a second time, because
    /// what has come there may soon be gone.
    pub is_known: bool,
}

impl Quiet {
    pub fn new(hand: Arc<Hand>, elements: Arc<Elements>) -> Quiet {
        Quiet {
            hand,
            elements,
            menus: menu::Menus::default(),
            called: Cell::default(),
            found: Cell::default(),
            leads: false,
            appears: Duration::ZERO,
            is_known: false,
        }
    }

    pub fn rest(&self) {
        self.hand.rest();
    }

    /// Carry out one step, if it can be done without the real mouse and keyboard. `aimed` is the app that keys are
    /// meant for when they name none.
    pub fn act(&mut self, step: &Step, aimed: Option<&App>, stops: &mut dyn Stops) -> Result<Done, No> {
        let named = step.app.as_deref();
        let held = step.modifiers.as_slice();
        let keys_for = || match (named, aimed) {
            (Some(name), _) => allowed(running(name)?),
            (None, Some(app)) => Ok(app.clone()),
            (None, None) => needs_front("no app is chosen yet"),
        };
        let (how, app) = match &step.what {
            Do::Click { at, button, count } => {
                let spot = self.spot_in_time(named, at, Wants::Any, stops)?;
                if self.is_known && step.window.is_some_and(|window| window != spot.target.window) {
                    return refuse(format!("another window of {} lies there now", spot.target.app.name));
                }
                stops.uses(&spot.target.app)?;
                match spot.target.kind {
                    // The click works without, so nobody waits for it.
                    Kind::Chromium { takes_clicks: true, .. } => self.elements.trees.wake(&spot.target),
                    _ => self.elements.trees.page(&spot.target, &|| stops.check().is_ok()),
                }
                (self.click(&spot, *button, *count, held, stops)?, spot.target.app)
            }
            // With a key held it means something else, such as to zoom.
            Do::Scroll { .. } | Do::Drag { .. } if !held.is_empty() => {
                return needs_front("only the real mouse does that with a key held");
            }
            Do::Scroll { at, dx, dy } => {
                let spot = self.spot_in_time(named, at, Wants::Any, stops)?;
                stops.uses(&spot.target.app)?;
                self.elements.trees.page(&spot.target, &|| stops.check().is_ok());
                (self.scroll(&spot, *dx, *dy, stops)?, spot.target.app)
            }
            Do::Drag { from, to, .. } => {
                let spot = self.spot(named, &Place::At(*from), Wants::Any)?;
                stops.uses(&spot.target.app)?;
                (self.drag(&spot, *to, stops)?, spot.target.app)
            }
            Do::Type { into: Some(place), text } => {
                let spot = self.spot_in_time(named, place, Wants::Text, stops)?;
                stops.uses(&spot.target.app)?;
                (self.type_text(&spot.target, spot.node.as_ref(), text, stops)?, spot.target.app)
            }
            Do::Type { into: None, text } => {
                let target = target(&keys_for()?, None)?;
                stops.uses(&target.app)?;
                (self.type_text(&target, None, text, stops)?, target.app)
            }
            Do::Key(key) => {
                let target = target(&keys_for()?, None)?;
                stops.uses(&target.app)?;
                (self.key(&target, key, held, stops)?, target.app)
            }
            Do::Move(_) => return needs_front("only the real mouse can hover"),
            Do::Catch { .. } | Do::Wait(_) | Do::OpenApp { .. } | Do::Open { .. } => {
                return needs_front("not an action in a window");
            }
        };
        Ok(Done { how, app })
    }

    /// The same, and what is called by its name may still have to appear.
    fn spot_in_time(&self, app: Option<&str>, place: &Place, wants: Wants, stops: &dyn Stops) -> Result<Spot, No> {
        let began = Instant::now();
        loop {
            let found = self.spot(app, place, wants);
            let comes = |why: &str| why.contains(elements::ABSENT) || why.contains("no window");
            let is_missing = matches!(&found, Err(No::Refused(why)) if comes(&why.message));
            if !is_missing || !matches!(place, Place::Named { .. }) || began.elapsed() >= self.appears {
                return found;
            }
            stops.check()?;
            sleep(APPEARS);
        }
    }

    /// The window and the control that a place stands for.
    fn spot(&self, app: Option<&str>, place: &Place, wants: Wants) -> Result<Spot, No> {
        let spot = self.find(app, place, wants)?;
        self.called.set(spot.called.clone());
        self.found.set(matches!(place, Place::Element(_) | Place::Named { .. }).then_some(spot.at));
        Ok(spot)
    }

    fn find(&self, app: Option<&str>, place: &Place, wants: Wants) -> Result<Spot, No> {
        let app = app.map(running).transpose()?.map(allowed).transpose()?;
        match place {
            Place::At(at) => {
                let app = match app {
                    Some(app) => app,
                    None => match desktop::at(at.0, at.1) {
                        Ok(there) if is_bar(&there.app) => return needs_front("Eyeline's own bar is there"),
                        Ok(there) => there.app,
                        Err(e) => return needs_front(e),
                    },
                };
                Ok(Spot { target: target(&app, Some(*at))?, at: *at, node: None, called: None })
            }
            Place::Middle | Place::Area { .. } => {
                let app = app.map_or_else(desktop::keyboard_target, Ok).or_else(needs_front)?;
                let target = target(&allowed(app)?, None)?;
                let mut meant = None;
                if let Place::Area { across } = place {
                    self.elements.trees.page(&target, &|| true);
                    meant = areas::meant(&target, *across);
                }
                let (at, node) = meant.unwrap_or((target.frame.middle(), None));
                Ok(Spot { target, at, node, called: None })
            }
            Place::Element(id) | Place::Named { came: Some(id), .. } => {
                let spot = self.elements.find(*id)?;
                match app.filter(|app| app.pid != spot.target.app.pid) {
                    Some(app) => refuse(format!("element {id} is in {}, not in {}", spot.target.app.name, app.name)),
                    None => Ok(spot),
                }
            }
            Place::Named { name, role, .. } => {
                let app = app.map_or_else(desktop::keyboard_target, Ok).or_else(refuse)?;
                Ok(self.elements.named(&target(&allowed(app)?, None)?, name, role.as_deref(), wants)?)
            }
        }
    }

    /// The window that a step is meant for, before anything is done there. `at` is the place that it goes to, if it names one.
    pub fn window_meant(&self, step: &Step, at: Option<Point>, aimed: Option<&App>) -> Option<Target> {
        if let Some(Place::Element(id) | Place::Named { came: Some(id), .. }) = step.place() {
            return Some(self.elements.find(*id).ok()?.target);
        }
        let app = match (&step.app, at) {
            (Some(name), _) => running(name).ok()?,
            (None, Some((x, y))) => desktop::at(x, y).ok()?.app,
            (None, None) => aimed?.clone(),
        };
        target(&allowed(app).ok()?, at).ok().filter(|target| target.window != 0)
    }

    /// What a click or a text at a place is about to hit, or the field that a text without one goes into.
    pub fn about(&self, step: &Step, aimed: Option<&App>) -> About {
        let field = |app: Option<App>| Some((None, focused(&app?)?));
        let found = match &step.what {
            Do::Click { at: at @ Place::At(point), .. } | Do::Type { into: Some(at @ Place::At(point)), .. } => {
                let spot = self.find(step.app.as_deref(), at, Wants::Any).ok();
                let there = spot.and_then(|spot| elements::Elements::at(&spot.target, *point));
                there.map(|(called, facts)| (Some(called), facts))
            }
            Do::Type { into: None, .. } => match &step.app {
                Some(name) => field(running(name).ok()),
                None => field(aimed.cloned()),
            },
            // The one that is named is looked at when it is found.
            Do::Type { into: Some(Place::Element(id) | Place::Named { came: Some(id), .. }), .. } => {
                let spot = self.elements.find(*id).ok();
                spot.and_then(|spot| Some((spot.called, spot.node?.facts().ok()?)))
            }
            Do::Type { into: Some(Place::Named { name, .. }), .. } => {
                let is_search = names_a_search(name);
                return About { called: None, is_search, is_secret: false };
            }
            _ => None,
        };
        let Some((called, facts)) = found else { return About::default() };
        let is_search =
            facts.role == "AXSearchField" || facts.is_address() || facts.is_text() && names_a_search(&facts.label);
        About { called: called.filter(|called| !called.label.is_empty()), is_search, is_secret: facts.is_secret() }
    }

    /// The app and the point of the desktop that a place stands for, for the real mouse.
    pub fn point(&self, app: Option<&str>, place: &Place) -> Result<(App, Point), ActError> {
        let spot = self.spot(app, place, Wants::Any)?;
        Ok((spot.target.app, spot.at))
    }

    pub fn tell_open(&self, name: &str) {
        self.hand.tell(Rect::default().middle(), Doing::Open, name, By::Background);
    }

    /// Show a folder or open a document, in the app that is named or else the one that the system takes for it.
    pub fn open(
        &mut self,
        path: &Path,
        app: Option<&str>,
        front: bool,
        stops: &mut dyn Stops,
    ) -> Result<(App, How), ActError> {
        stops.check()?;
        self.tell_open(app.unwrap_or(desk::files()));
        desk::open(path, app, front, &|| stops.check().is_ok()).map_err(|e| ActError::new(409, e))
    }

    /// Show a page of the web in a new tab, in the app that is named or else the default browser.
    pub fn open_url(
        &mut self,
        url: &str,
        app: Option<&str>,
        front: bool,
        stops: &mut dyn Stops,
    ) -> Result<(App, How), ActError> {
        stops.check()?;
        self.tell_open(app.unwrap_or("the browser"));
        desk::open_url(url, app, front, &|| stops.check().is_ok()).map_err(|e| ActError::new(409, e))
    }

    /// Whether the owner is somewhere that leaves room for this. In the very window that is meant, they come first.
    fn room(&self, target: &Target, stops: &mut dyn Stops) -> Result<Room, No> {
        stops.check()?;
        let Ok(front) = desktop::keyboard_target() else { return Ok(Room::Beside) };
        if front.pid != target.app.pid {
            return Ok(Room::Free);
        }
        if !is_in_front(target, &front) {
            return Ok(Room::Beside);
        }
        stops.still()?;
        Ok(Room::Free)
    }

    /// Right before something is done: nobody has stopped it while the app was asked about its controls, which can take
    /// long. The hand shows it.
    fn begin(&self, spot: &Spot, doing: Doing, stops: &dyn Stops) -> Result<(), No> {
        stops.check()?;
        stops.goes_out();
        self.hand.tell(spot.at, doing, &spot.target.app.name, By::Background);
        Ok(())
    }

    pub fn click(
        &mut self,
        spot: &Spot,
        button: Button,
        count: u32,
        modifiers: &[Modifier],
        stops: &mut dyn Stops,
    ) -> Result<How, No> {
        let room = if is_choice(spot) { Room::Free } else { self.room(&spot.target, stops)? };
        if self.is_known && takes_clicks(&spot.target) && room == Room::Free {
            return self.post_click(spot, button, count, modifiers, stops);
        }
        let node = spot.node.clone().or_else(|| desk::hit(&spot.target, spot.at));
        stops.check()?;
        let mut why = format!("{} has no control there that works in the background", spot.target.app.name);
        if let Some(node) = node.filter(|_| modifiers.is_empty()) {
            let tried = match (button, count) {
                (Button::Left, 1) => self.press(spot, node, room, stops)?,
                (Button::Left, 2) => self.perform_near(spot, node, "AXOpen", stops)?,
                // The menu lies on top of everything and takes the keys, which would be in the way of an owner at work.
                (Button::Right, 1) if room == Room::Free && desktop::hands_off() >= STILL => match spot.target.kind {
                    // Not every list opens its menu when it is asked to.
                    Kind::Native if desk::posts() => Tried::Post,
                    _ => self.perform_near(spot, node, "AXShowMenu", stops)?,
                },
                _ => Tried::Nothing,
            };
            match tried {
                Tried::Sent(how) => return Ok(how),
                Tried::Post if room == Room::Free && desk::posts() => {
                    return self.post_click(spot, button, count, modifiers, stops);
                }
                Tried::Place(what) => {
                    why = format!("a click on {what} needs its exact place, which only the real mouse can tell it");
                }
                Tried::No(reason) => why = reason,
                Tried::Post | Tried::Nothing => {}
            }
        }
        // In a browser a right click that is sent this way can arrive as a left one.
        if takes_clicks(&spot.target) && room == Room::Free && button != Button::Right {
            return self.post_click(spot, button, count, modifiers, stops);
        }
        needs_front(if room == Room::Beside { beside(&spot.target) } else { why })
    }

    /// Send the click to that window alone, whatever the app will do with it.
    fn post_click(
        &mut self,
        spot: &Spot,
        button: Button,
        count: u32,
        modifiers: &[Modifier],
        stops: &mut dyn Stops,
    ) -> Result<How, No> {
        self.room(&spot.target, stops)?;
        self.begin(spot, Doing::Click, stops)?;
        for nth in 1..=count {
            stops.check()?;
            desk::click(&spot.target, spot.at, button, nth, modifiers).map_err(|e| ActError::new(500, e))?;
        }
        Ok(How::Sent)
    }

    /// Use the control at a place the way a click would.
    fn press(&mut self, spot: &Spot, node: Node, room: Room, stops: &dyn Stops) -> Result<Tried, No> {
        let kind = spot.target.kind;
        // Whoever names a control means all of it.
        let is_place = spot.node.is_none();
        let posts = takes_clicks(&spot.target) && room == Room::Free;
        let chain = chain(node)?;
        let row_from = chain.iter().position(|(_, facts)| facts.role == "AXRow");
        for (i, (node, facts)) in chain.iter().enumerate() {
            if is_container(&facts.role) {
                break;
            }
            // The name in a list is often a text field. A click there means its row.
            if facts.is_text() && row_from.is_none_or(|row| row < i) {
                if room == Room::Beside {
                    return Ok(Tried::No(beside(&spot.target)));
                }
                let has_lines =
                    facts.role == "AXTextArea" && facts.value.as_ref().is_some_and(|v| !v.trim().is_empty());
                if is_place && has_lines && posts {
                    return Ok(Tried::Place(facts.called()));
                }
                self.begin(spot, Doing::Click, stops)?;
                return Ok(match focus(node, facts, spot.target.app.pid) {
                    // Nobody knows where in these lines the cursor is.
                    true if is_place && has_lines => Tried::Sent(How::Sent),
                    true => Tried::Sent(How::Done),
                    false => Tried::No(format!("{} does not take the keyboard in the background", facts.called())),
                });
            }
            // It takes the text as its choice while it is closed.
            if self.leads && facts.is_box() && kind.is_web() && is_closed(node, spot.target.app.pid) {
                if room == Room::Beside {
                    return Ok(Tried::No(beside(&spot.target)));
                }
                self.begin(spot, Doing::Click, stops)?;
                if focus(node, facts, spot.target.app.pid) {
                    return Ok(Tried::Sent(How::Done));
                }
            }
            let is_button =
                matches!(facts.role.as_str(), "AXButton" | "AXCheckBox" | "AXRadioButton" | "AXPopUpButton");
            let takes_press = node.can("AXPress");
            if (takes_press || is_button) && !facts.enabled {
                return refuse(format!("{} is greyed out, so it was left alone", facts.called()));
            }
            let is_whole = !is_place || is_control(facts, kind) || (!posts && is_small(facts));
            if takes_press && is_whole {
                self.begin(spot, Doing::Click, stops)?;
                match node.perform("AXPress") {
                    Ok(()) => return Ok(Tried::Sent(shown(node, facts))),
                    Err(Fault::Perhaps) => return Ok(Tried::Sent(How::Sent)),
                    Err(Fault::Gone) => return refuse(GONE),
                    Err(Fault::No(_)) => continue,
                }
            }
            let is_chosen = matches!(facts.role.as_str(), "AXRow" | "AXCell" | "AXImage" | "AXGroup")
                && node.settable("AXSelected");
            if is_chosen && (is_whole || !kind.is_web()) {
                if room == Room::Beside {
                    return Ok(Tried::No(beside(&spot.target)));
                }
                self.begin(spot, Doing::Click, stops)?;
                match node.set("AXSelected", Value::Yes(true)) {
                    Ok(()) => return Ok(Tried::Sent(proved(|| node.is("AXSelected")))),
                    Err(Fault::Perhaps) => return Ok(Tried::Sent(How::Sent)),
                    Err(Fault::Gone) => return refuse(GONE),
                    Err(Fault::No(_)) => continue,
                }
            }
            if (takes_press || is_chosen) && !is_whole {
                return Ok(Tried::Place(facts.called()));
            }
            // These take a click in the background although they offer nothing for it.
            if is_button {
                return Ok(Tried::Post);
            }
        }
        Ok(Tried::Nothing)
    }

    /// Ask the control there, or what it lies in, for one certain action.
    fn perform_near(&mut self, spot: &Spot, node: Node, action: &str, stops: &dyn Stops) -> Result<Tried, No> {
        for (node, facts) in chain(node)? {
            if is_container(&facts.role) {
                break;
            }
            if !node.can(action) {
                continue;
            }
            let has_places = !is_control(&facts, spot.target.kind) && facts.frame.w.min(facts.frame.h) > SMALL;
            if action == "AXShowMenu" && spot.node.is_none() && has_places {
                return Ok(Tried::Place(facts.called()));
            }
            self.begin(spot, Doing::Click, stops)?;
            return match node.perform(action) {
                Ok(()) | Err(Fault::Perhaps) => Ok(Tried::Sent(How::Sent)),
                Err(Fault::Gone) => refuse(GONE),
                Err(Fault::No(why)) => Ok(Tried::No(why)),
            };
        }
        Ok(Tried::Nothing)
    }

    /// Type into `field`, or into whatever has the keyboard inside `target`.
    pub fn type_text(
        &mut self,
        target: &Target,
        field: Option<&Node>,
        text: &str,
        stops: &mut dyn Stops,
    ) -> Result<How, No> {
        let room = self.room(target, stops)?;
        not_secret()?;
        self.elements.trees.page(target, &|| stops.check().is_ok());
        let node = field.cloned().or_else(|| desk::focused(target.app.pid).filter(|_| room == Room::Free));
        let Some(node) = node else {
            return needs_front(match room {
                Room::Beside => beside(target),
                Room::Free => format!("{} does not say what has its keyboard", target.app.name),
            });
        };
        let facts = facts(&node)?;
        if facts.is_secret() {
            return refuse(SECRET);
        }
        let spot = Spot { target: target.clone(), at: facts.frame.middle(), node: Some(node.clone()), called: None };
        let choices = if facts.role == "AXPopUpButton" { desk::choices(&node) } else { Vec::new() };
        if !choices.is_empty() {
            return self.choose(&spot, &node, &facts, &choices, text, stops);
        }
        let is_box = facts.is_box() && target.kind.is_web() && desk::posts() && room == Room::Free;
        if is_box && is_closed(&node, target.app.pid) {
            return self.choose_by_letters(&spot, &node, &facts, text, stops);
        }
        if room == Room::Beside {
            // Only a control that takes its text whole can be filled beside the owner.
            if facts.is_text() && is_plain(&node, target.kind) && !text.contains(['\n', '\r', '\t']) {
                self.begin(&spot, Doing::Type, stops)?;
                return fill(&node, &facts, text);
            }
            return needs_front(beside(target));
        }
        if target.kind == Kind::Canvas {
            return needs_front(format!("{} takes typed text only in front", target.app.name));
        }
        if !desk::posts() {
            if field.is_some() {
                mark_address(&node, &facts, target.kind);
            }
            let how = self.write(&spot, &node, &facts, text, stops)?;
            // What is typed next goes on in the same field.
            if field.is_some() {
                focus(&node, &facts, target.app.pid);
            }
            return Ok(how);
        }
        if !facts.is_text() {
            return self.type_keys(&spot, None, text, stops);
        }
        if field.is_some() && !focus(&node, &facts, target.app.pid) {
            return needs_front(format!("{} does not take the keyboard in the background", facts.called()));
        }
        self.begin(&spot, Doing::Type, stops)?;
        if field.is_some() {
            mark_address(&node, &facts, target.kind);
        }
        if target.kind == Kind::Native && node.settable("AXSelectedText") {
            return self.insert(&spot, &node, &facts, text, stops);
        }
        if is_plain(&node, target.kind) {
            return self.fill_lines(&spot, &node, text, stops);
        }
        self.type_keys(&spot, Some(&node), text, stops)
    }

    /// Typing into a box of choices takes the one that is called so, without opening the box.
    fn choose(
        &mut self,
        spot: &Spot,
        node: &Node,
        facts: &Facts,
        choices: &[String],
        text: &str,
        stops: &dyn Stops,
    ) -> Result<How, No> {
        let wanted = text.trim().to_lowercase();
        let Some(which) = choices.iter().position(|choice| choice.trim().to_lowercase() == wanted) else {
            return refuse(format!("{} has no {:?}; it offers {}", facts.called(), text.trim(), choices.join(", ")));
        };
        self.begin(spot, Doing::Type, stops)?;
        match desk::choose(node, which) {
            Ok(()) => Ok(proved(|| node.text("AXValue").is_some_and(|now| now.trim() == choices[which].trim()))),
            Err(Fault::Perhaps) => Ok(How::Sent),
            Err(Fault::Gone) => refuse(GONE),
            Err(Fault::No(why)) => refuse(why),
        }
    }

    /// The same for a box on a page that does not tell what it offers. It goes to the choice that begins with these letters.
    fn choose_by_letters(
        &mut self,
        spot: &Spot,
        node: &Node,
        facts: &Facts,
        text: &str,
        stops: &mut dyn Stops,
    ) -> Result<How, No> {
        let wanted = text.trim();
        let holds = || value(node).trim().to_lowercase();
        let name = facts.called();
        if !focus(node, facts, spot.target.app.pid) {
            return refuse(format!("{name} does not take the keyboard; click it and then the choice"));
        }
        if holds() == wanted.to_lowercase() {
            return Ok(How::Done);
        }
        match self.type_keys(spot, Some(node), wanted, stops) {
            Err(No::NeedsFront(why)) => return refuse(format!("{why}; click {name} and then the choice")),
            went => went?,
        };
        if proved(|| holds().starts_with(&wanted.to_lowercase())) == How::Done {
            // Only part of a name may fit several of them.
            return Ok(if holds() == wanted.to_lowercase() { How::Done } else { How::Sent });
        }
        let now = value(node);
        refuse(format!("{name} did not go to {wanted:?} and holds {now:?}; click it to see what it offers"))
    }

    /// Where no key can be sent to one app alone, only a field that takes text without the keyboard is written to.
    fn write(&mut self, spot: &Spot, node: &Node, facts: &Facts, text: &str, stops: &mut dyn Stops) -> Result<How, No> {
        let inserts = node.settable("AXSelectedText");
        if !facts.is_text() || text.contains(keys_in(facts)) || !(inserts || is_plain(node, spot.target.kind)) {
            return needs_front(format!("{} takes this text only in front", spot.target.app.name));
        }
        self.begin(spot, Doing::Type, stops)?;
        if inserts {
            return self.insert(spot, node, facts, text, stops);
        }
        self.go_on(spot, Some(node), 0, stops)?;
        fill(node, facts, text)
    }

    /// Put text where the cursor of a native field is, as if it were pasted. In a field of one line, a line break is
    /// the Return key.
    fn insert(
        &mut self,
        spot: &Spot,
        node: &Node,
        facts: &Facts,
        text: &str,
        stops: &mut dyn Stops,
    ) -> Result<How, No> {
        let keys = keys_in(facts);
        let mut how = How::Done;
        let mut typed = 0;
        for piece in lines(text, keys) {
            self.go_on(spot, Some(node), typed, stops)?;
            if piece.starts_with(keys) {
                self.key_to(spot, node, if piece == "\t" { "tab" } else { "enter" }, &[], typed)?;
                how = How::Sent;
                typed += piece.chars().count();
                if typed < text.chars().count() {
                    // It may have moved to another field. The rest goes there, by the way that field takes.
                    sleep(ASK_AGAIN * 2);
                    let rest: String = text.chars().skip(typed).collect();
                    return self
                        .type_text(&spot.target, None, &rest, stops)
                        .map_err(|no| after(typed, no))
                        .map(|_| How::Sent);
                }
                continue;
            }
            let before = length(node);
            match node.set("AXSelectedText", Value::Text(piece)) {
                Ok(()) => {
                    let there = |now: usize| before.is_some_and(|before| now != before) || value(node).contains(piece);
                    if proved(|| length(node).is_some_and(there) || value(node).contains(piece)) == How::Sent {
                        how = How::Sent;
                    }
                }
                Err(Fault::Perhaps) => how = How::Sent,
                Err(Fault::Gone) => return Err(after(typed, No::Refused(ActError::new(409, GONE)))),
                Err(Fault::No(why)) if typed == 0 => return needs_front(why),
                Err(Fault::No(why)) => return Err(after(typed, No::Refused(ActError::new(409, why)))),
            }
            typed += piece.chars().count();
        }
        Ok(how)
    }

    /// Text for a plain field of a web page, which takes a new value whole. Line breaks and tabs are keys.
    fn fill_lines(&mut self, spot: &Spot, node: &Node, text: &str, stops: &mut dyn Stops) -> Result<How, No> {
        let mut typed = 0;
        let mut how = How::Sent;
        for piece in lines(text, &['\n', '\r', '\t']) {
            self.go_on(spot, Some(node), typed, stops)?;
            if piece.starts_with(['\n', '\r', '\t']) {
                self.key_to(spot, node, if piece == "\t" { "tab" } else { "enter" }, &[], typed)?;
                typed += piece.chars().count();
                if typed < text.chars().count() {
                    sleep(ASK_AGAIN * 2);
                    let rest: String = text.chars().skip(typed).collect();
                    return self.type_text(&spot.target, None, &rest, stops).map_err(|no| after(typed, no));
                }
                return Ok(How::Sent);
            }
            how = fill(node, &facts(node)?, piece).map_err(|no| after(typed, no))?;
            typed += piece.chars().count();
        }
        Ok(how)
    }

    /// Text as real keys, sent to the app alone. What no key of this keyboard gives needs the front.
    fn type_keys(&mut self, spot: &Spot, node: Option<&Node>, text: &str, stops: &mut dyn Stops) -> Result<How, No> {
        let app = &spot.target.app;
        if let Some(c) = text.chars().find(|c| !matches!(c, '\n' | '\r' | '\t') && !desk::has_key(*c)) {
            return needs_front(format!("no key of this keyboard gives {c:?}, which {} needs", app.name));
        }
        self.begin(spot, Doing::Type, stops)?;
        let text = text.replace("\r\n", "\n");
        let is_address = node.is_some_and(|node| facts(node).is_ok_and(|facts| facts.is_address()));
        for (typed, c) in text.chars().enumerate() {
            let turned = typed > 0 && matches!(text.chars().nth(typed - 1), Some('\n' | '\t'));
            self.go_on(spot, node.filter(|_| typed % 10 == 0 && !turned), typed, stops)?;
            if let Some(node) = node.filter(|_| is_address && typed > 0 && matches!(c, '\n' | '\r')) {
                take_back_completion(node, app.pid);
            }
            let sent = match c {
                '\n' | '\r' => desk::key(app.pid, "enter", &[]),
                '\t' => desk::key(app.pid, "tab", &[]),
                c => desk::character(app.pid, c),
            };
            sent.map_err(|e| after(typed, No::Refused(ActError::new(500, e))))?;
            sleep(KEY_GAP);
        }
        Ok(How::Sent)
    }

    /// Before each part of a text: nobody has stopped it, no password field has come up, the owner has not come to
    /// this window, and the keyboard is still where it was.
    fn go_on(&self, spot: &Spot, node: Option<&Node>, typed: usize, stops: &mut dyn Stops) -> Result<(), No> {
        let stopped = |no| after(typed, no);
        stops.check().map_err(No::from).map_err(stopped)?;
        not_secret().map_err(stopped)?;
        if typed == 0 {
            return Ok(());
        }
        if self.room(&spot.target, stops).map_err(stopped)? == Room::Beside {
            return Err(after(typed, No::Refused(ActError::new(409, beside(&spot.target)))));
        }
        let focused = desk::focused(spot.target.app.pid);
        if focused.as_ref().is_some_and(|now| facts(now).is_ok_and(|facts| facts.is_secret())) {
            return Err(after(typed, No::Refused(ActError::new(409, SECRET))));
        }
        if node.is_some() && focused.is_some() && focused.as_ref() != node {
            return Err(after(typed, No::Refused(ActError::new(409, "the keyboard moved to another field"))));
        }
        Ok(())
    }

    fn key_to(&self, spot: &Spot, node: &Node, key: &str, modifiers: &[Modifier], typed: usize) -> Result<(), No> {
        // For a native field this is what Return does, and it needs no window in front.
        if key == "enter" && modifiers.is_empty() && spot.target.kind == Kind::Native && node.can("AXConfirm") {
            match node.perform("AXConfirm") {
                Ok(()) | Err(Fault::Perhaps) => return Ok(()),
                Err(_) => {}
            }
        }
        if key == "enter" && modifiers.is_empty() && typed > 0 && facts(node).is_ok_and(|facts| facts.is_address()) {
            take_back_completion(node, spot.target.app.pid);
        }
        desk::key(spot.target.app.pid, key, modifiers).map_err(|e| after(typed, No::Refused(ActError::new(500, e))))
    }

    /// A key, or a shortcut by way of the menu item that has it.
    pub fn key(
        &mut self,
        target: &Target,
        key: &str,
        modifiers: &[Modifier],
        stops: &mut dyn Stops,
    ) -> Result<How, No> {
        let app = &target.app;
        if self.room(target, stops)? == Room::Beside {
            return needs_front(beside(target));
        }
        not_secret()?;
        // The menus are there without the page. Only what types something has to know the field.
        if !menu::is_shortcut(key, modifiers) || key.eq_ignore_ascii_case("v") {
            self.elements.trees.page(target, &|| stops.check().is_ok());
        }
        let node = desk::focused(app.pid);
        let focused = node.as_ref().and_then(|node| node.facts().ok());
        if focused.as_ref().is_some_and(Facts::is_secret) {
            return refuse(SECRET);
        }
        // What was typed there has chosen already.
        if is_return(key) && modifiers.is_empty() && is_in_closed_box(app) {
            return Ok(How::Done);
        }
        let at = focused.map_or(target.frame, |facts| facts.frame);
        let spot = Spot { target: target.clone(), at: at.middle(), node: node.clone(), called: None };
        if menu::is_shortcut(key, modifiers)
            && let Some(item) = self.menus.find(app.pid, key, modifiers)
        {
            if !item.is("AXEnabled") {
                stops.check()?;
                if *modifiers == [desk::command()]
                    && let Some(node) = &spot.node
                    && let Some(how) = self.edit(&spot, node, key, stops)?
                {
                    return Ok(how);
                }
                return needs_front(format!("that command is greyed out while {} is in the background", app.name));
            }
            self.begin(&spot, Doing::Key, stops)?;
            return match item.perform("AXPress") {
                Ok(()) | Err(Fault::Perhaps) => Ok(How::Sent),
                Err(Fault::Gone) => refuse(GONE),
                Err(Fault::No(why)) => needs_front(why),
            };
        }
        if !desk::posts() {
            stops.check()?;
            if *modifiers == [desk::command()]
                && let Some(node) = &spot.node
                && let Some(how) = self.edit(&spot, node, key, stops)?
            {
                return Ok(how);
            }
            return needs_front(format!("{} takes this key only in front", app.name));
        }
        // Of what a native app does with the Command key, only moving the cursor works without a menu.
        let for_menus = target.kind == Kind::Native && modifiers.contains(&desk::command()) && key.chars().count() == 1;
        if target.kind == Kind::Canvas || for_menus {
            return needs_front(format!("no menu of {} has that key", app.name));
        }
        self.begin(&spot, Doing::Key, stops)?;
        match node {
            Some(node) => self.key_to(&spot, &node, key, modifiers, 0)?,
            None => desk::key(app.pid, key, modifiers).map_err(|e| ActError::new(500, e))?,
        }
        Ok(How::Sent)
    }

    /// Select All, Copy and Cut without their menu items, which an app without the keyboard greys out. Paste would
    /// have to read what the owner copied, which macOS asks them about.
    fn edit(&self, spot: &Spot, field: &Node, key: &str, stops: &dyn Stops) -> Result<Option<How>, No> {
        if !facts(field)?.is_text() || !field.settable("AXSelectedTextRange") {
            return Ok(None);
        }
        let key = menu::key_name(key);
        if key == "a" {
            let Some(all) = length(field) else { return Ok(None) };
            self.begin(spot, Doing::Key, stops)?;
            return match field.set("AXSelectedTextRange", Value::Range(0, all)) {
                Ok(()) => Ok(Some(proved(|| field.range("AXSelectedTextRange") == Some((0, all))))),
                Err(Fault::Perhaps) => Ok(Some(How::Sent)),
                Err(Fault::Gone) => refuse(GONE),
                Err(Fault::No(_)) => Ok(None),
            };
        }
        if !matches!(key.as_str(), "c" | "x") {
            return Ok(None);
        }
        let Some(text) = field.text("AXSelectedText").filter(|text| !text.is_empty()) else { return Ok(None) };
        if key == "x" && !field.settable("AXSelectedText") {
            return Ok(None);
        }
        self.begin(spot, Doing::Key, stops)?;
        desk::copy(&text);
        if key == "x" && field.set("AXSelectedText", Value::Text("")).is_err() {
            return Ok(Some(How::Sent));
        }
        Ok(Some(How::Done))
    }

    pub fn scroll(&mut self, spot: &Spot, dx: i32, dy: i32, stops: &mut dyn Stops) -> Result<How, No> {
        let room = self.room(&spot.target, stops)?;
        let node = spot.node.clone().or_else(|| desk::hit(&spot.target, spot.at));
        let kind = spot.target.kind;
        let Some(node) = node.filter(|_| kind != Kind::Canvas) else {
            return needs_front(format!("{} scrolls only under the mouse", spot.target.app.name));
        };
        self.begin(spot, Doing::Scroll, stops)?;
        if !kind.is_web() || desk::may_scroll("AXWebArea") || !is_in_page(&node) {
            let mut how = None;
            for (bar, steps) in [(DOWN, dy), (ACROSS, dx)] {
                stops.check()?;
                if steps != 0
                    && let Some(did) = slide_bar(&node, bar, steps)
                {
                    how = Some(did);
                }
            }
            if let Some(how) = how {
                return Ok(how);
            }
        }
        if kind == Kind::Safari && room == Room::Free {
            return self.wheel(spot, dx, dy, stops);
        }
        // Whether anything listens to a wheel is certain only where a bar shows it.
        if kind == Kind::Native
            && desk::posts()
            && let Some((_, _, bar)) = bar_of(&node, if dy == 0 { ACROSS } else { DOWN })
        {
            let before = bar.number("AXValue");
            self.wheel(spot, dx, dy, stops)?;
            return Ok(proved(|| bar.number("AXValue") != before));
        }
        if dy != 0
            && kind.is_web()
            && let Some(node) = next_in_view(&node, spot, dy)
        {
            let before = node.facts().map(|facts| facts.frame).unwrap_or_default();
            stops.check()?;
            return match node.perform("AXScrollToVisible") {
                Ok(()) => Ok(proved(|| node.facts().is_ok_and(|now| !now.frame.is_near(&before)))),
                Err(Fault::Perhaps) => Ok(How::Sent),
                Err(_) => needs_front(format!("{} scrolls only under the mouse", spot.target.app.name)),
            };
        }
        needs_front(format!("nothing at that place of {} scrolls in the background", spot.target.app.name))
    }

    /// Turn the wheel over that window alone.
    fn wheel(&mut self, spot: &Spot, dx: i32, dy: i32, stops: &mut dyn Stops) -> Result<How, No> {
        self.room(&spot.target, stops)?;
        self.begin(spot, Doing::Scroll, stops)?;
        desk::wheel(&spot.target, spot.at, dx, dy).map_err(|e| ActError::new(500, e))?;
        Ok(How::Sent)
    }

    /// A drag along a slider sets its value. No other drag works in the background.
    pub fn drag(&mut self, from: &Spot, to: Point, stops: &mut dyn Stops) -> Result<How, No> {
        self.room(&from.target, stops)?;
        let node = desk::hit(&from.target, from.at);
        let slider = node.map(chain).transpose()?.unwrap_or_default().into_iter().find(|(_, f)| f.role == "AXSlider");
        let Some((node, facts)) = slider.filter(|(node, _)| node.settable("AXValue")) else {
            return needs_front("only sliders can be dragged in the background");
        };
        let (Some(low), Some(high)) = (node.number("AXMinValue"), node.number("AXMaxValue")) else {
            return needs_front("this slider does not say how far it goes");
        };
        let upright = facts.frame.h > facts.frame.w;
        let along =
            if upright { 1.0 - (to.1 - facts.frame.y) / facts.frame.h } else { (to.0 - facts.frame.x) / facts.frame.w };
        let wanted = low + (high - low) * along.clamp(0.0, 1.0);
        self.begin(from, Doing::Drag, stops)?;
        match node.set("AXValue", Value::Number(wanted)) {
            Ok(()) => Ok(proved(|| {
                node.number("AXValue").is_some_and(|now| (now - wanted).abs() <= (high - low).abs() / 20.0)
            })),
            Err(Fault::Perhaps) => Ok(How::Sent),
            Err(_) => needs_front("this slider does not move in the background"),
        }
    }
}

/// What became of one way to do it.
enum Tried {
    Sent(How),
    /// Nothing was sent, but this kind of control takes a click that is sent to its window.
    Post,
    /// Nothing was sent, because this would not be told where it was clicked.
    Place(String),
    /// Nothing was sent, for this reason.
    No(String),
    Nothing,
}

const GONE: &str = "that control is no longer there, so nothing was done; look again";
#[cfg(target_os = "macos")]
pub const SECRET: &str = "a password field has the keyboard, so nothing can be typed until the user leaves it";
/// Only macOS always knows. The others ask the app, and one that does not answer may have one.
#[cfg(not(target_os = "macos"))]
pub const SECRET: &str = "a password field has the keyboard, or its app does not tell what has it, so nothing can be \
                          typed until the user leaves it";

fn allowed(app: App) -> Result<App, No> {
    if is_bar(&app) {
        return refuse(BAR);
    }
    desk::may_use(&app).or_else(refuse)?;
    Ok(app)
}

/// An item of a menu that is open behind the owner's app. The menu takes their keys until it is closed, so nobody
/// waits for their hands before choosing from it.
fn is_choice(spot: &Spot) -> bool {
    let is_item = |node: &Node| node.facts().is_ok_and(|facts| facts.role == "AXMenuItem");
    spot.node.as_ref().is_some_and(is_item) && desktop::front().is_some_and(|front| front.pid != spot.target.app.pid)
}

/// The window of an app at a place, or the one it works in.
fn target(app: &App, at: Option<Point>) -> Result<Target, No> {
    desk::target(app, at, desk::kind(app)).or_else(needs_front)
}

/// Whether this very window has the keyboard, when that app is in front.
fn is_in_front(target: &Target, front: &App) -> bool {
    let is_near = |window: Rect| window.is_near(&target.frame);
    front.pid == target.app.pid && desk::key_window(front.pid).is_none_or(is_near)
}

fn beside(target: &Target) -> String {
    format!("the owner is using another window of {}", target.app.name)
}

fn not_secret() -> Result<(), No> {
    if desktop::secure_input() { refuse(SECRET) } else { Ok(()) }
}

/// Say how much of a text went out before it stopped.
fn after(typed: usize, no: No) -> No {
    if typed == 0 {
        return no;
    }
    let so_far = format!(" (the first {typed} characters were typed)");
    No::Refused(match no {
        No::NeedsFront(why) => ActError::new(409, why + &so_far),
        No::Refused(e) if e.message.contains("characters were typed") => e,
        No::Refused(e) => ActError::new(e.status, e.message + &so_far),
    })
}

fn facts(node: &Node) -> Result<Facts, No> {
    match node.facts() {
        Ok(facts) => Ok(facts),
        Err(Fault::Gone) => refuse(GONE),
        Err(Fault::Perhaps) => needs_front("the app does not answer"),
        Err(Fault::No(why)) => needs_front(why),
    }
}

/// A control and what it lies in, from the inside out.
fn chain(node: Node) -> Result<Vec<(Node, Facts)>, No> {
    let mut found = vec![(node.clone(), facts(&node)?)];
    let mut here = node;
    while found.len() < CLIMB {
        let Some(parent) = here.parent() else { break };
        let Ok(facts) = parent.facts() else { break };
        found.push((parent.clone(), facts));
        here = parent;
    }
    Ok(found)
}

/// Whether an app of this kind takes a click that is sent to a place in a window behind others.
fn takes_clicks(target: &Target) -> bool {
    matches!(target.kind, Kind::Chromium { takes_clicks: true, .. })
}

/// Whether a click anywhere on it means the same, so that pressing it, which tells it no place, is as good. A map, a board
/// or a timeline that a page or an app draws itself wants to know where.
fn is_control(facts: &Facts, kind: Kind) -> bool {
    match facts.role.as_str() {
        "AXLink"
        | "AXCheckBox"
        | "AXRadioButton"
        | "AXPopUpButton"
        | "AXMenuButton"
        | "AXMenuItem"
        | "AXMenuBarItem"
        | "AXDisclosureTriangle" => true,
        // In a page anything can call itself a button.
        "AXButton" => !kind.is_web() || facts.frame.w.min(facts.frame.h) <= SMALL,
        "AXRow" => !kind.is_web(),
        _ => false,
    }
}

/// Such as an icon, or one square of a board. A slider is small too, and has places.
fn is_small(facts: &Facts) -> bool {
    let has_places = matches!(facts.role.as_str(), "AXSlider" | "AXIncrementor" | "AXScrollBar");
    !has_places && !facts.frame.is_empty() && facts.frame.w.max(facts.frame.h) <= SMALL
}

/// Holds controls, and is none itself: pressing it would mean something else than the place that was clicked.
fn is_container(role: &str) -> bool {
    matches!(
        role,
        "AXWindow"
            | "AXApplication"
            | "AXWebArea"
            | "AXScrollArea"
            | "AXSplitGroup"
            | "AXTabGroup"
            | "AXToolbar"
            | "AXTable"
            | "AXOutline"
            | "AXBrowser"
            | "AXSheet"
            | "AXMenuBar"
    )
}

fn proved(mut shows: impl FnMut() -> bool) -> How {
    let began = Instant::now();
    loop {
        if shows() {
            return How::Done;
        }
        if began.elapsed() >= SHOWS {
            return How::Sent;
        }
        sleep(ASK_AGAIN);
    }
}

/// Whether a control that shows its state changed it. A plain button shows nothing, so nobody waits for it.
fn shown(node: &Node, before: &Facts) -> How {
    let has_state = matches!(before.role.as_str(), "AXCheckBox" | "AXRadioButton" | "AXDisclosureTriangle")
        || before.subrole == "AXTabButton";
    if !has_state {
        return How::Sent;
    }
    let was_on = before.role == "AXRadioButton" && before.value.as_deref() == Some("1");
    proved(|| node.facts().is_ok_and(|now| was_on || now.value != before.value || now.selected != before.selected))
}

pub fn is_return(key: &str) -> bool {
    ["enter", "return"].contains(&key.to_lowercase().as_str())
}

/// Give a field the keyboard of its own app, and see that it has it.
fn focus(node: &Node, facts: &Facts, pid: u32) -> bool {
    if facts.focused && desk::focused(pid).as_ref() == Some(node) {
        return true;
    }
    let asked = node.set("AXFocused", Value::Yes(true));
    !matches!(asked, Err(Fault::No(_) | Fault::Gone))
        && proved(|| node.is("AXFocused") || desk::focused(pid).as_ref() == Some(node)) == How::Done
}

/// A field whose whole text can be written at once. Editors such as the one of Gmail look the same but would lose
/// their formatting and not notice the change; they have parts inside, and a plain field has none.
fn is_plain(node: &Node, kind: Kind) -> bool {
    let takes_it = node.settable("AXValue");
    takes_it && (!kind.is_web() || kind == Kind::Safari || node.children("").is_empty())
}

fn value(node: &Node) -> String {
    node.text("AXValue").unwrap_or_default()
}

fn length(node: &Node) -> Option<usize> {
    node.number("AXNumberOfCharacters").map(|n| n as usize)
}

/// Whoever names the address field of a browser means all of it. The browser does not always mark the old address by itself, and then
/// the new one stood in front of it. A field of a page that is called "Email address" keeps what it holds.
fn mark_address(node: &Node, facts: &Facts, kind: Kind) {
    if kind.is_web()
        && facts.is_address()
        && !is_in_page(node)
        && let Some(all) = length(node)
    {
        let _ = node.set("AXSelectedTextRange", Value::Range(0, all));
    }
}

/// A browser completes what is typed into its address field, and Return would open that: "face" goes to facebook.com. What it
/// has added is selected, so the key that deletes forward takes it away.
fn take_back_completion(node: &Node, pid: u32) {
    sleep(COMPLETES);
    if node.range("AXSelectedTextRange").is_none_or(|(_, over)| over > 0) {
        let _ = desk::key(pid, "delete", &[]);
        sleep(KEY_GAP);
    }
}

/// What is a key in this field and no part of its text.
fn keys_in(facts: &Facts) -> &'static [char] {
    match facts.role.as_str() {
        "AXTextArea" if desk::posts() => &['\t'],
        "AXTextArea" => &[],
        _ => &['\n', '\r', '\t'],
    }
}

/// Write the field's text anew, with `text` in the place of what is selected.
fn fill(node: &Node, facts: &Facts, text: &str) -> Result<How, No> {
    let old: Vec<u16> = facts.value.clone().unwrap_or_default().encode_utf16().collect();
    let (at, over) = node.range("AXSelectedTextRange").unwrap_or((old.len(), 0));
    let at = at.min(old.len());
    let end = (at + over).min(old.len());
    let new = String::from_utf16_lossy(&old[..at]) + text + &String::from_utf16_lossy(&old[end..]);
    match node.set("AXValue", Value::Text(&new)) {
        // A web page can show something else than it says here, so this is no proof.
        Ok(()) | Err(Fault::Perhaps) => Ok(How::Sent),
        Err(Fault::Gone) => refuse(GONE),
        Err(Fault::No(why)) => needs_front(why),
    }
}

/// A text cut at each of `keys`, which stand alone.
fn lines<'a>(mut text: &'a str, keys: &'a [char]) -> impl Iterator<Item = &'a str> {
    std::iter::from_fn(move || {
        let end = match text.find(keys) {
            Some(0) if text.starts_with("\r\n") => 2,
            Some(0) => 1,
            Some(at) => at,
            None => text.len(),
        };
        let (piece, rest) = text.split_at(end);
        text = rest;
        (!piece.is_empty()).then_some(piece)
    })
}

/// Whether a control is part of a web page, and not of the browser around it.
fn is_in_page(node: &Node) -> bool {
    let mut here = Some(node.clone());
    for _ in 0..40 {
        let Some(node) = here else { return false };
        if node.facts().is_ok_and(|facts| facts.role == "AXWebArea") {
            return true;
        }
        here = node.parent();
    }
    true
}

#[cfg(any(not(target_os = "macos"), test))]
/// Whether a command works on what has the keyboard, as Copy does. An app in the background has nothing that has it, and
/// would do nothing without saying so.
pub fn needs_keyboard(keys: &menu::Shortcut) -> bool {
    let only_ctrl = keys.ctrl && !keys.shift && !keys.alt && !keys.meta;
    only_ctrl && ["a", "c", "v", "x", "y", "z", "insert"].contains(&keys.key.as_str())
}

const DOWN: &str = "AXVerticalScrollBar";
const ACROSS: &str = "AXHorizontalScrollBar";

/// The area that a control lies in and that scrolls this way, with its scroll bar.
fn bar_of(node: &Node, which: &str) -> Option<(Node, Facts, Node)> {
    let mut here = node.clone();
    for _ in 0..12 {
        let facts = here.facts().ok()?;
        if desk::may_scroll(&facts.role)
            && let Ok(bar) = here.element(which)
        {
            return Some((here, facts, bar));
        }
        here = here.parent()?;
    }
    None
}

/// Move the scroll bar of the area that a control lies in.
fn slide_bar(node: &Node, which: &str, steps: i32) -> Option<How> {
    let (area, facts, bar) = bar_of(node, which)?;
    let upright = which == DOWN;
    let long = |r: Rect| if upright { r.h } else { r.w };
    let now = bar.number("AXValue").filter(|_| bar.settable("AXValue"))?;
    let moved = || bar.number("AXValue").is_some_and(|at| (at - now).abs() > f64::EPSILON);
    // An area that does not say how much it holds could only go by whole pages. AppKit answers that with an error and
    // does it all the same, and some areas go the wrong way.
    let inside = area.elements("AXContents").first().and_then(Node::frame)?;
    let hidden = (long(inside) - long(facts.frame)).max(1.0);
    let to = (now + f64::from(steps) * desk::step(facts.frame) / hidden).clamp(0.0, 1.0);
    if (to - now).abs() < f64::EPSILON {
        return Some(How::Done);
    }
    match bar.set("AXValue", Value::Number(to)) {
        Ok(()) => Some(proved(moved)),
        Err(Fault::Perhaps) => Some(How::Sent),
        Err(_) => None,
    }
}

/// The part of a page that comes into view after about this many scroll steps.
fn next_in_view(node: &Node, spot: &Spot, dy: i32) -> Option<Node> {
    let mut page = node.clone();
    for _ in 0..40 {
        if page.facts().ok()?.role == "AXWebArea" {
            break;
        }
        page = page.parent()?;
    }
    let view = spot.target.frame;
    let wanted = f64::from(dy) * desk::step(view);
    let (mut left, mut open, mut best) = (1500, vec![page], None::<(f64, Node)>);
    while let Some(node) = open.pop() {
        left -= 1;
        if left == 0 {
            break;
        }
        let Ok(facts) = node.facts() else { continue };
        let f = facts.frame;
        // How far the page moves until all of it is in view.
        let moves = if dy > 0 { f.y + f.h - (view.y + view.h) } else { f.y - view.y };
        let under = spot.at.0 >= f.x && spot.at.0 < f.x + f.w && f.h > 0.0 && f.h < view.h;
        let off = (moves - wanted).abs();
        if under && moves * wanted > 0.0 && best.as_ref().is_none_or(|(least, _)| off < *least) {
            best = Some((off, node.clone()));
        }
        open.extend(node.children(&facts.role));
    }
    best.map(|(_, node)| node)
}

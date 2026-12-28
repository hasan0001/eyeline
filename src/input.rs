//! Clicks, typing and the rest for AI clients. One worker thread carries out every action in order. It first tries
//! to do it in the background (`quiet`), where the owner's pointer and the app in front stay as they are. What only
//! the real mouse and keyboard can do waits until the owner's hands are still, and is put back afterwards.

#![cfg_attr(not(feature = "input"), allow(dead_code))]

#[cfg(all(feature = "input", not(test)))]
#[cfg_attr(target_os = "linux", path = "input/driver_linux.rs")]
mod driver;
/// Tests act on a fake desktop that a test can also change by hand.
#[cfg(test)]
#[path = "input/fake.rs"]
pub mod driver;
#[cfg(any(windows, test))]
#[cfg_attr(test, allow(dead_code))]
mod keyboard;
#[cfg(target_os = "macos")]
#[cfg_attr(test, allow(dead_code))]
pub mod keys;
#[cfg(target_os = "macos")]
mod pointer;
#[cfg(target_os = "macos")]
#[cfg_attr(test, allow(unused_imports))]
pub use pointer::{flag, turned};
mod catch;
mod guard;
mod halts;
mod pause;
mod tasks;
#[cfg(any(feature = "input", test))]
mod worker;
/// Builds without input support refuse to start input.
#[cfg(not(any(feature = "input", test)))]
mod worker {
    pub fn start<J, S, O, H>(_: J, _: S, _: O, _: H) -> Result<(), String> {
        Err("this build has no input support (cargo feature \"input\")".into())
    }
}

#[cfg(not(test))]
pub(crate) use crate::apps as desktop;
#[cfg(test)]
pub(crate) use driver as desktop;

use crate::apps::{App, RAISE_TIMEOUT, START_TIMEOUT};
use crate::bar;
use crate::hand::Hand;
use crate::hub::{Frame, Hub, lock};
use crate::orders::record::Record;
use crate::quiet::{Rect, elements::Elements};
use crate::settings::Store;
pub use guard::{Care, Of, Scenes};
pub use halts::STOPPED;
use halts::{Halts, Who};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::sleep;
use std::time::{Duration, Instant};
pub use tasks::{BAR_SESSION, EYE, Task};

/// The most in one request.
pub const MAX_ACTIONS: usize = 100;
/// Browsers and systems take longer addresses, but no person means one.
const LONGEST_URL: usize = 2000;
/// The most `wait` time one request may ask for, summed over its actions.
const MAX_WAIT_MS: u64 = 10_000;
/// So long all that one request names may take to come, in all. The wait for its turn is taken off that, so with its own waits and
/// with the owner's hands at work it stays below the 55 seconds that a connector has for one call. Only whoever has to wait long
/// for the worker once more, after the name has come, can get above that. Then the connector hangs up, and the rest is left out.
const COMES: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 20 });
/// The most things that one step presses by itself as they come, how long it takes for them in all if the AI does not say, and
/// how long all such steps of one request may take together.
const MOST_CAUGHT: f64 = 60.0;
const CATCHES: Duration = Duration::from_secs(10);
const LONGEST_CATCH: Duration = Duration::from_secs(30);
/// macOS cuts the text of one key event at this many UTF-16 units.
const PIECE_UNITS: usize = 20;
/// How long the system gets to deliver keys before the next look at who has the keyboard.
const KEYS_SETTLE: Duration = Duration::from_millis(20);
/// How many points one step of a scroll moves on macOS, whichever way it is done. Elsewhere it is a notch of the wheel,
/// which moves most apps by about 100.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub const SCROLL_STEP: i32 = 40;
/// The owner's hands have left the mouse and keyboard once nothing came from them for this long.
pub const STILL: Duration = Duration::from_millis(700);
/// How long one request waits in all for the owner to finish what they are doing.
const PATIENCE: Duration = if cfg!(test) { Duration::from_millis(400) } else { Duration::from_secs(10) };
/// How long a task in the background waits for that in all. It does so without keeping the others from their work.
const BEHIND: Duration = if cfg!(test) { Duration::from_millis(2000) } else { Duration::from_secs(25) };
/// How long a request waits until the one of somebody else is done, and how often it looks.
const TURN: Duration = Duration::from_secs(20);
const TURN_CHECK: Duration = Duration::from_millis(5);
/// How long a wait goes on before the next look at whether it still should.
const WAIT_CHECK: Duration = Duration::from_millis(100);
/// What an AI is told when they did not.
const AT_WORK: &str = "the owner was using the mouse and keyboard the whole time, so the rest was left out; look \
                       again, then send what is still to do";
/// What an AI is told while the owner has not switched input on.
const OFF: &str = "the owner has not let AIs use the mouse and keyboard; they can, in the Eyeline window";
/// How long the action in hand may take to stop when eyeline ends.
const END_LIMIT: Duration = Duration::from_secs(2);
const GONE: &str = "the client hung up, so the rest was left out";
const BUSY: &str = "busy: another action is still running; send this one when it has finished";
/// The owner allows or refuses things in the bar, so an agent must not do it for them.
pub const BAR: &str =
    "Eyeline's own bar is for the user alone, so nothing was opened or typed there; work in another app";

/// How an action was carried out: straight in its app, or with the real mouse and keyboard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum By {
    #[default]
    Background,
    Mouse,
}

/// `Done` was seen to have happened. `Sent` was delivered, and nothing shows yet what came of it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum How {
    Done,
    Sent,
}

/// What became of one action.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Outcome {
    pub by: By,
    pub result: How,
    /// What there is to tell of one that did several things by itself.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub says: Option<String>,
}

impl Outcome {
    pub fn of(by: By, result: How) -> Outcome {
        Outcome { by, result, says: None }
    }
}

/// Which ways an action may take.
#[derive(Deserialize, Clone, Copy, Debug, Default, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// In the background if that works, else with the real mouse.
    #[default]
    Auto,
    /// Never with the real mouse.
    Background,
    Mouse,
}

#[derive(Deserialize, Clone, Copy, Debug, Default, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Button {
    #[default]
    Left,
    Right,
    Middle,
}

#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(try_from = "String", rename_all = "lowercase")]
pub enum Modifier {
    Ctrl,
    Shift,
    Alt,
    Meta,
}

impl TryFrom<String> for Modifier {
    type Error = String;

    fn try_from(name: String) -> Result<Modifier, String> {
        match name.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => Ok(Modifier::Ctrl),
            "shift" => Ok(Modifier::Shift),
            "alt" | "option" => Ok(Modifier::Alt),
            "meta" | "cmd" | "command" | "super" | "win" => Ok(Modifier::Meta),
            _ => Err(format!("unknown modifier {name:?}")),
        }
    }
}

/// Coordinates are pixels in the frame image the client holds.
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Action {
    Move {
        x: f64,
        y: f64,
    },
    Click {
        x: Option<f64>,
        y: Option<f64>,
        #[serde(default)]
        button: Button,
        count: Option<u32>,
    },
    Drag {
        from: [f64; 2],
        to: [f64; 2],
        #[serde(default)]
        button: Button,
    },
    Scroll {
        x: Option<f64>,
        y: Option<f64>,
        #[serde(default)]
        dx: i32,
        #[serde(default)]
        dy: i32,
    },
    /// With a place, a click there and then the text.
    Type {
        x: Option<f64>,
        y: Option<f64>,
        text: String,
    },
    Key {
        key: String,
    },
    Wait {
        ms: u64,
    },
    /// Start the app named by `app` if it is not running. With `front`, bring it to the front.
    OpenApp {
        #[serde(default)]
        front: bool,
    },
    /// Show a folder or a page of the web, or open a document. Without `path` and `url`, `name` says what it is called.
    Open {
        path: Option<PathBuf>,
        url: Option<String>,
        #[serde(default)]
        front: bool,
    },
}

/// An action, the app it is meant for (name or bundle id), the modifier keys held while it runs (`type`,
/// `wait` and `open_app` hold none), and the frame its coordinates refer to: frame `seq` (default: newest),
/// and the size `w` x `h` of the image the client was shown (default: the frame's working size). Instead of
/// coordinates, `element` is the number of a control from `/elements`, and `name` is what a control says. With `within`, that
/// many seconds, a control of just that name may still have to come. A click with an `area` presses whatever newly appears there,
/// so many `times` and `within` so many seconds in all.
#[derive(Deserialize)]
pub struct Item {
    app: Option<String>,
    #[serde(default)]
    modifiers: Vec<Modifier>,
    seq: Option<u64>,
    w: Option<u32>,
    h: Option<u32>,
    /// The picture showed this window alone.
    window: Option<i64>,
    element: Option<u64>,
    name: Option<String>,
    role: Option<String>,
    within: Option<f64>,
    area: Option<Value>,
    times: Option<f64>,
    #[serde(default)]
    mode: Mode,
    #[serde(flatten)]
    action: Action,
}

/// Where an action goes.
#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    /// A point of the desktop.
    At((f64, f64)),
    Element(u64),
    Named {
        name: String,
        role: Option<String>,
        /// So long it may take to come. Then only the whole name counts.
        within: Option<Duration>,
        /// It has come, and has this number.
        came: Option<u64>,
    },
    /// The middle of the window in which its app works.
    Middle,
    /// What scrolls that way in that window.
    Area {
        across: bool,
    },
}

/// What is to be done, in points of the desktop. `Catch` presses so many of the things that newly appear in an area, which was
/// chosen in the picture `seen`.
#[derive(Clone, Debug)]
pub enum Do {
    Move((f64, f64)),
    Click { at: Place, button: Button, count: u32 },
    Catch { area: Rect, times: u32, within: Duration, seen: Space },
    Drag { from: (f64, f64), to: (f64, f64), button: Button },
    Scroll { at: Place, dx: i32, dy: i32 },
    Type { into: Option<Place>, text: String },
    Key(String),
    Wait(Duration),
    OpenApp { front: bool },
    Open { which: Which, front: bool },
}

/// A file or folder, or a page of the web.
#[derive(Clone, Debug)]
pub enum Which {
    At(PathBuf),
    Called(String),
    Page(String),
}

#[derive(Clone, Debug)]
pub struct Step {
    /// The window whose picture its places are from.
    pub window: Option<i64>,
    pub app: Option<String>,
    pub modifiers: Vec<Modifier>,
    pub mode: Mode,
    pub what: Do,
}

impl Step {
    /// Where it clicks, scrolls or types, if it says that.
    pub fn place(&self) -> Option<&Place> {
        match &self.what {
            Do::Click { at, .. } | Do::Scroll { at, .. } | Do::Type { into: Some(at), .. } => Some(at),
            _ => None,
        }
    }

    /// What it names has come and has this number, which is good for now only. So whoever wants to do the same again takes it out,
    /// and the name is still there.
    pub fn found(mut self, id: Option<u64>) -> Step {
        if let Do::Click { at, .. } | Do::Scroll { at, .. } | Do::Type { into: Some(at), .. } = &mut self.what
            && let Place::Named { came, .. } = at
        {
            *came = id;
        }
        self
    }

    /// How long what it names may take to come, if the AI has said so.
    pub fn within(&self) -> Option<Duration> {
        if let Some(Place::Named { within, .. }) = self.place() { *within } else { None }
    }
}

#[derive(Debug)]
pub struct ActError {
    pub status: u16,
    pub message: String,
    /// The actions before the one that failed were carried out.
    pub did: Vec<Outcome>,
    /// Nothing has been done of that one, because the owner or the conversation with them is at work there. It may be
    /// tried again.
    pub later: bool,
    /// The window is not as the AI knows it, so it needs a new picture before it goes on.
    pub look: bool,
    /// Nothing has been done of that one, because what it names may still have to come.
    pub comes: bool,
}

impl ActError {
    pub fn new(status: u16, message: impl Into<String>) -> ActError {
        ActError { status, message: message.into(), did: Vec::new(), later: false, look: false, comes: false }
    }
}

/// A running app by its name or bundle id.
pub fn running(name: &str) -> Result<App, ActError> {
    let found = desktop::running(name).or_else(|e| fail(409, format!("cannot list the running apps ({e})")))?;
    found.map_or_else(|| fail(409, format!("no running app is called {name:?}; start it with open_app first")), Ok)
}

pub fn is_bar(app: &App) -> bool {
    app.bundle_id.as_deref() == Some(bar::BUNDLE_ID)
}

fn fail<T>(status: u16, message: impl Into<String>) -> Result<T, ActError> {
    Err(ActError::new(status, message))
}

/// One action, one array of actions, or the `actions` array of a WebSocket message.
pub fn parse_items(v: &Value) -> Result<Vec<Item>, ActError> {
    let list = match v {
        Value::Array(a) => a.as_slice(),
        other => std::slice::from_ref(other),
    };
    if list.is_empty() || list.len() > MAX_ACTIONS {
        return fail(400, format!("send between 1 and {MAX_ACTIONS} actions"));
    }
    list.iter().map(parse_item).collect()
}

fn parse_item(v: &Value) -> Result<Item, ActError> {
    let mut item: Item = serde_json::from_value(v.clone()).or_else(|e| fail(400, format!("bad action: {e}")))?;
    // Small models say it like this, and mean nothing else by it, also when `app` says where they were before.
    if matches!(item.action, Action::OpenApp { .. }) && item.name.as_ref().is_some_and(|name| !name.trim().is_empty()) {
        item.app = item.name.take();
    }
    if let Some(why) = item.area_is_wrong() {
        return fail(400, format!("bad action: {why}"));
    }
    if item.area.is_some() {
        return Ok(item);
    }
    let named = item.element.is_some() || item.name.is_some();
    let may_come = item.element.is_none() && item.name.as_ref().is_some_and(|name| !name.trim().is_empty());
    match (&item.app, &item.action) {
        (Some(name), _) if name.trim().is_empty() => fail(400, "bad action: app is empty"),
        (None, Action::OpenApp { .. }) => fail(400, "bad action: open_app needs app, a name or bundle id"),
        (_, Action::Open { path: None, url: None, .. }) if item.name.is_none() => {
            fail(400, "bad action: open needs path, url, or name for what the file or folder is called")
        }
        (_, Action::Open { path: Some(_), url: Some(_), .. }) => {
            fail(400, "bad action: open takes path or url, not both")
        }
        (_, Action::Open { url: Some(url), .. }) if !is_page(url) => {
            fail(400, "bad action: url is the whole address of a page and begins with https:// or http://")
        }
        (_, Action::Click { x, y, .. }) if !named && (x.is_none() || y.is_none()) => {
            fail(400, "bad action: click needs x and y, or the number of an element")
        }
        (_, Action::Scroll { x, y, .. } | Action::Type { x, y, .. }) if x.is_some() != y.is_some() => {
            fail(400, "bad action: x and y go together")
        }
        // Whoever waits for a place would press whatever has come there. What has a number is there already.
        (_, Action::Click { .. } | Action::Scroll { .. } | Action::Type { .. } | Action::Key { .. })
            if item.within.is_some_and(|within| within < 0.0 || (within > 0.0 && !may_come)) =>
        {
            fail(
                400,
                "bad action: within is a number of seconds and goes with name alone, the whole name of what has to come",
            )
        }
        _ => Ok(item),
    }
}

/// Whether this is the address of a page of the web. Other addresses start programs or open files.
fn is_page(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    let rest = ["https://", "http://"].into_iter().find_map(|scheme| lower.strip_prefix(scheme));
    let host = rest.and_then(|rest| rest.split(['/', '?', '#']).next()).unwrap_or_default();
    let is_clean = url.chars().all(|c| c.is_ascii_graphic() && !"\"<>\\^`{|}".contains(c));
    // What stands before an @ only looks like the host.
    !host.is_empty() && !host.contains('@') && is_clean && url.len() <= LONGEST_URL
}

/// Where an image sits on the screen.
#[derive(Clone, Copy, Debug)]
pub struct Space {
    origin: (f64, f64),
    screen: (f64, f64),
    image: (f64, f64),
}

impl Space {
    fn point(&self, x: f64, y: f64) -> Result<(f64, f64), String> {
        let (iw, ih) = self.image;
        if iw <= 0.0 || ih <= 0.0 {
            return Err(format!("the image size {iw}x{ih} must be above 0"));
        }
        if !(0.0..=iw).contains(&x) || !(0.0..=ih).contains(&y) {
            return Err(format!("({x}, {y}) is outside the {iw}x{ih} frame"));
        }
        let to = |p: f64, i: f64, o: f64, s: f64| (o + p / i * s).min(o + s - 1.0);
        Ok((to(x, iw, self.origin.0, self.screen.0), to(y, ih, self.origin.1, self.screen.1)))
    }

    /// A part of the image, as a part of the desktop. An AI rounds, so it may reach over the edge by a little.
    fn part(&self, [x, y, w, h]: [f64; 4]) -> Result<Rect, String> {
        let (wide, high) = self.image;
        let (right, bottom) = (x + w, y + h);
        if x < 0.0 || y < 0.0 || right > wide + ROUNDED || bottom > high + ROUNDED {
            return Err(format!(
                "area is [x, y, width, height], and this one goes from ({x}, {y}) to ({right}, {bottom}), beyond the \
                 {wide}x{high} picture"
            ));
        }
        let (from, to) = (self.point(x, y)?, self.point(right.min(wide), bottom.min(high))?);
        Ok(Rect { x: from.0, y: from.1, w: to.0 - from.0, h: to.1 - from.1 })
    }

    /// The pixel of the image that shows this point of the desktop.
    fn pixel(&self, (x, y): (f64, f64)) -> (i64, i64) {
        let to = |p: f64, i: f64, o: f64, s: f64| ((p - o) * i / s.max(1.0)).round() as i64;
        (to(x, self.image.0, self.origin.0, self.screen.0), to(y, self.image.1, self.origin.1, self.screen.1))
    }
}

/// So many pixels an area may reach over the edge of the picture.
const ROUNDED: f64 = 2.0;

impl Item {
    fn area(&self) -> Option<[f64; 4]> {
        let sides: Vec<f64> = self.area.as_ref()?.as_array()?.iter().filter_map(Value::as_f64).collect();
        <[f64; 4]>::try_from(sides).ok()
    }

    /// Whether this asks to press what appears in an area, and does so in a way that means nothing.
    fn area_is_wrong(&self) -> Option<&'static str> {
        if self.area.is_none() {
            let why = "times goes with area, and says how many things to press there; for a double click give count";
            return self.times.filter(|times| *times != 1.0).map(|_| why);
        }
        let Action::Click { x: None, y: None, button: Button::Left, count: None | Some(1) } = self.action else {
            return Some(
                "area goes with a plain click alone, without x, y, button and count: it presses each thing that newly appears \
                 there once",
            );
        };
        let is_whole = |times: f64| (1.0..=MOST_CAUGHT).contains(&times) && times.fract() == 0.0;
        let is_long = |within: f64| within > 0.0 && within <= LONGEST_CATCH.as_secs_f64();
        if self.element.is_some() || self.name.is_some() || !self.modifiers.is_empty() {
            Some("area stands alone, without element, name and modifiers; app and window may say where it is")
        } else if self.area().is_none_or(|[.., w, h]| w <= 0.0 || h <= 0.0) {
            Some("area is [x, y, width, height] in pixels of the picture, such as [100, 200, 800, 400]")
        } else if !self.times.is_none_or(is_whole) {
            Some("times is a whole number from 1 to 60, the most things to press in that area")
        } else if !self.within.is_none_or(is_long) {
            Some("with area, within is the time for all of them: more than 0 and at most 30 seconds")
        } else {
            None
        }
    }

    /// Where the picture lies that the coordinates of this action refer to.
    fn space(&self, hub: &Hub) -> Result<Space, String> {
        let image = |w: u32, h: u32| (self.w.unwrap_or(w) as f64, self.h.unwrap_or(h) as f64);
        if let Some(window) = self.window {
            let frame = crate::quiet::window_frame(window).ok_or("the window in that picture is gone; look again")?;
            let screen = (frame.w, frame.h);
            return Ok(Space { origin: (frame.x, frame.y), screen, image: image(frame.w as u32, frame.h as u32) });
        }
        // `seq` only picks the screen geometry, which hardly ever changes, so a frame that fell out of
        // the history is answered with the newest one.
        let meta = hub
            .meta(self.seq)
            .or_else(|| hub.meta(None))
            .ok_or_else(|| "no frame has been captured yet".to_string())?;
        Ok(Space {
            origin: (meta.screen.x as f64, meta.screen.y as f64),
            screen: (meta.screen.width as f64, meta.screen.height as f64),
            image: image(meta.width, meta.height),
        })
    }

    fn place(&self, x: Option<f64>, y: Option<f64>, hub: &Hub) -> Result<Option<Place>, String> {
        Ok(match (self.element, &self.name, x.zip(y)) {
            (Some(id), ..) => Some(Place::Element(id)),
            (_, Some(name), _) => {
                let within = self.within.filter(|within| *within > 0.0);
                let within = within.map(|within| Duration::from_secs_f64(within.min(COMES.as_secs_f64())));
                Some(Place::Named { name: name.clone(), role: self.role.clone(), within, came: None })
            }
            (.., Some((x, y))) => Some(Place::At(self.space(hub)?.point(x, y)?)),
            _ => None,
        })
    }

    fn on_screen(self, hub: &Hub) -> Result<Step, String> {
        if let Some(area) = self.area() {
            let (seen, times) = (self.space(hub)?, self.times.unwrap_or(1.0) as u32);
            let within = self.within.map_or(CATCHES, Duration::from_secs_f64);
            let what = Do::Catch { area: seen.part(area)?, times, within, seen };
            return Ok(Step { window: self.window, app: self.app, modifiers: self.modifiers, mode: self.mode, what });
        }
        let what = match &self.action {
            Action::Move { x, y } => Do::Move(self.space(hub)?.point(*x, *y)?),
            Action::Click { x, y, button, count } => Do::Click {
                at: self.place(*x, *y, hub)?.unwrap_or(Place::Middle),
                button: *button,
                count: count.unwrap_or(1).clamp(1, 3),
            },
            Action::Drag { from, to, button } => {
                let space = self.space(hub)?;
                Do::Drag { from: space.point(from[0], from[1])?, to: space.point(to[0], to[1])?, button: *button }
            }
            Action::Scroll { x, y, dx, dy } => {
                let at = self.place(*x, *y, hub)?.unwrap_or(Place::Area { across: *dy == 0 });
                Do::Scroll { at, dx: *dx, dy: *dy }
            }
            Action::Type { x, y, text } => Do::Type { into: self.place(*x, *y, hub)?, text: text.clone() },
            Action::Key { key } => Do::Key(key.clone()),
            Action::Wait { ms } => Do::Wait(Duration::from_millis(*ms)),
            Action::OpenApp { front } => Do::OpenApp { front: *front },
            Action::Open { path, url, front } => {
                let which = match (path, url) {
                    (Some(path), _) => Which::At(path.clone()),
                    (_, Some(url)) => Which::Page(url.clone()),
                    _ => Which::Called(self.name.clone().unwrap_or_default()),
                };
                Do::Open { which, front: *front }
            }
        };
        Ok(Step { window: self.window, app: self.app, modifiers: self.modifiers, mode: self.mode, what })
    }
}

/// How long these steps may take at most.
fn longest(steps: &[Step]) -> Duration {
    let mut time = Duration::from_secs(30) + PATIENCE;
    for step in steps {
        // Every step may first bring an app forward and later another one back, and long text goes out key by key.
        time += RAISE_TIMEOUT * 2;
        time += match &step.what {
            Do::Wait(time) => *time,
            Do::OpenApp { .. } | Do::Open { .. } => START_TIMEOUT,
            Do::Type { text, .. } => KEYS_SETTLE * 2 * text.chars().count() as u32,
            _ => Duration::ZERO,
        };
    }
    time
}

/// The client that sent some actions.
#[derive(Clone)]
pub struct Asker {
    /// Tells one connector from another. Empty for a client that names no session.
    pub session: String,
    /// What of all that this client does at the same time.
    pub task: Task,
    /// Whether it still waits for the answer. The rest of the actions is left out once it does not.
    pub waits: Arc<dyn Fn() -> bool + Send + Sync>,
    /// How many stops of the user there had been when it asked. `Input::act` fills it in.
    pub since: u64,
    /// How closely its steps are watched.
    pub care: Care,
}

type Did = Result<Vec<Outcome>, ActError>;

struct Job {
    steps: Vec<Step>,
    asker: Asker,
    reply: mpsc::Sender<Did>,
}

#[derive(Default)]
struct Shared {
    /// The agent waits for the owner's hands to be still.
    waiting: AtomicBool,
    /// Counts these waits so every WebSocket client can announce each one once.
    epoch: AtomicU64,
    /// The owner said that the agent may go on at once.
    go_on: AtomicBool,
    /// On for this run because of `--allow-input`, whatever the settings say.
    on_for_now: AtomicBool,
    /// A job is queued or running. Only one is allowed, so a request never waits behind another of the same client.
    busy: AtomicBool,
    /// Whose job that is, with their session, their task and the stops there had been, and how many conversations wait for
    /// their turn. Tasks in the background let them go first.
    holder: Mutex<Option<Asker>>,
    first: AtomicUsize,
    /// The same of those who wait for what a step names. They do not hold the worker for that.
    awaits: Mutex<Vec<Asker>>,
    /// So many steps press by themselves what comes. Until the last of them is over, the real mouse stays where they need it.
    catching: AtomicUsize,
    /// Eyeline is about to end, so nothing new may begin.
    ending: AtomicBool,
    /// What the user has stopped.
    halts: Halts,
    /// How the windows look that the AIs know.
    scenes: Scenes,
    /// What the eye's AI does for the last sentence.
    record: Record,
}

impl Shared {
    fn allowed(&self, owner: &Store) -> bool {
        self.on_for_now.load(SeqCst) || owner.get().allow_input
    }

    /// The owner ended everything: with the pause, with the switch, or by ending eyeline.
    fn ended(&self, owner: &Store) -> Result<(), ActError> {
        if self.ending.load(SeqCst) {
            return fail(503, "eyeline is ending");
        }
        if owner.get().paused {
            return fail(403, "eyeline is paused; its owner has to resume it");
        }
        if !self.allowed(owner) {
            return fail(403, OFF);
        }
        Ok(())
    }

    fn is_halted(&self, asker: &Asker) -> bool {
        self.halts.stops((&asker.session, Some(&asker.task.id)), asker.since)
    }

    /// Whether anybody still wants what this client has asked for.
    fn wanted(&self, asker: &Asker) -> Result<(), ActError> {
        if self.is_halted(asker) {
            return fail(409, STOPPED);
        }
        if (asker.waits)() { Ok(()) } else { fail(409, GONE) }
    }

    /// Sleep for a moment, or until the user says stop.
    fn doze(&self, time: Duration, asker: &Asker) {
        self.halts.sleep(time, (&asker.session, Some(&asker.task.id)), asker.since);
    }

    /// Whether something else of the same client goes on, also if that only waits. Once the user has stopped it, it is as good as
    /// over.
    fn is_at_work(&self, asker: &Asker, awaits: &[Asker]) -> bool {
        let is_own = |one: &Asker| one.who() == asker.who() && self.wanted(one).is_ok();
        (lock(&self.holder).as_ref().is_some_and(is_own) && self.busy.load(SeqCst)) || awaits.iter().any(is_own)
    }

    /// Rest for as long as anybody wants what comes after it.
    fn rest(&self, time: Duration, asker: &Asker, owner: &Store) -> Result<(), ActError> {
        let began = Instant::now();
        loop {
            self.doze(time.saturating_sub(began.elapsed()).min(WAIT_CHECK), asker);
            self.wanted(asker)?;
            self.ended(owner)?;
            if began.elapsed() >= time {
                return Ok(());
            }
        }
    }

    /// Wait for as long as the client does too.
    fn pause(&self, time: Duration, asker: &Asker) -> Result<(), ActError> {
        let began = Instant::now();
        while began.elapsed() < time {
            self.doze(time.saturating_sub(began.elapsed()).min(WAIT_CHECK), asker);
            self.wanted(asker)?;
        }
        Ok(())
    }
}

pub struct Input {
    /// The worker, from the first time it is needed: opening it makes macOS ask for a permission.
    jobs: Mutex<Option<mpsc::Sender<Job>>>,
    shared: Arc<Shared>,
    owner: Arc<Store>,
    pub hand: Arc<Hand>,
    pub elements: Arc<Elements>,
}

impl Input {
    /// Actions run while the owner's settings allow them. With `on_for_now` they also do in this run, until the
    /// owner switches them off.
    pub fn start(on_for_now: bool, owner: Arc<Store>) -> Result<Input, String> {
        let shared = Arc::new(Shared { on_for_now: on_for_now.into(), ..Shared::default() });
        let input = Input { jobs: Mutex::default(), shared, owner, hand: Arc::default(), elements: Arc::default() };
        if on_for_now {
            input.worker()?;
        }
        Ok(input)
    }

    fn worker(&self) -> Result<mpsc::Sender<Job>, String> {
        let mut jobs = lock(&self.jobs);
        if let Some(jobs) = &*jobs {
            return Ok(jobs.clone());
        }
        let (tx, rx) = mpsc::channel::<Job>();
        let quiet = crate::quiet::Quiet::new(self.hand.clone(), self.elements.clone());
        worker::start(rx, self.shared.clone(), self.owner.clone(), quiet)?;
        *jobs = Some(tx.clone());
        Ok(tx)
    }

    /// The owner lets AIs use the mouse and keyboard, or no longer does. Kept for the next start.
    pub fn allow(&self, on: bool) -> Result<(), String> {
        if on {
            // First, so that a missing permission is told to the owner, who is at the window now.
            self.worker()?;
        } else {
            self.shared.on_for_now.store(false, SeqCst);
        }
        let saved = self.owner.update(|s| s.allow_input = on);
        saved.map_err(|e| match on {
            true => format!("Eyeline could not save this ({e}), so nothing was changed."),
            false => format!(
                "AIs can no longer use the mouse and keyboard, but Eyeline could not save this ({e}). After a restart \
                 they may again."
            ),
        })?;
        Ok(())
    }

    /// "human" while an action waits for the owner to finish with the mouse and keyboard.
    pub fn state(&self) -> &'static str {
        match (self.shared.allowed(&self.owner), self.shared.waiting.load(SeqCst)) {
            (false, _) => "disabled",
            (true, false) => "agent",
            (true, true) => "human",
        }
    }

    /// Let go of the mouse and keyboard before the program ends: a button or key that is still down then would
    /// stay down.
    pub fn end(&self) {
        self.shared.ending.store(true, SeqCst);
        let began = Instant::now();
        while self.shared.busy.load(SeqCst) && began.elapsed() < END_LIMIT {
            sleep(Duration::from_millis(5));
        }
        self.elements.end();
    }

    pub fn record(&self) -> &Record {
        &self.shared.record
    }

    /// The user said stop. What is going on ends after the key or the click that is just on its way, what waits is refused,
    /// and so is everything new of the eye until they say something else. With `task`, all that holds for this one task of the
    /// eye only, and an empty one is the conversation with it.
    pub fn halt(&self, task: Option<&str>) {
        self.shared.halts.halt(task);
    }

    /// They have said something new. The owner's switch and their pause stay as they are.
    pub fn lift(&self, task: Option<&str>) {
        self.shared.halts.lift(task);
    }

    /// An eye has started an AI with this session.
    pub fn begins(&self, session: &str) {
        self.shared.halts.begins(session);
    }

    /// Whether the conversation with the eye is stopped now.
    pub fn is_halted(&self) -> bool {
        let halts = &self.shared.halts;
        halts.stops((BAR_SESSION, Some("")), halts.count())
    }

    /// How many stops there have been, and whether this one is stopped or was since the count `after`. If not, this waits
    /// for it, but no longer than `wait`.
    pub fn halted(&self, who: Who, after: Option<u64>, wait: Duration) -> (u64, bool) {
        let count = self.shared.halts.count();
        (count, self.shared.halts.sleep(wait, who, after.unwrap_or(count)))
    }

    pub fn human_epoch(&self) -> u64 {
        self.shared.epoch.load(SeqCst)
    }

    /// An AI gets this picture, so from now on it knows what that shows.
    pub fn shown(&self, session: &str, of: Of, frame: &Frame) {
        self.shared.scenes.show(session, of, frame);
    }

    /// Carry out all actions in order, and say for each how it went.
    pub fn act(&self, hub: &Arc<Hub>, items: Vec<Item>, asker: Asker) -> Did {
        let asker = Asker { since: self.shared.halts.count(), ..asker };
        self.shared.wanted(&asker)?;
        if !self.shared.allowed(&self.owner) {
            return fail(403, OFF);
        }
        let jobs = &self.worker().or_else(|e| fail(503, e))?;
        let steps =
            items.into_iter().map(|i| i.on_screen(hub)).collect::<Result<Vec<_>, _>>().or_else(|e| fail(400, e))?;
        let waits = steps.iter().try_fold(Duration::ZERO, |sum, step| match step.what {
            Do::Wait(time) => sum.checked_add(time),
            _ => Some(sum),
        });
        if waits.is_none_or(|waits| waits > Duration::from_millis(MAX_WAIT_MS)) {
            return fail(400, format!("the waits in one request add up to at most {MAX_WAIT_MS} ms"));
        };
        let catches =
            steps.iter().filter_map(|step| if let Do::Catch { within, .. } = step.what { Some(within) } else { None });
        if catches.sum::<Duration>() > LONGEST_CATCH {
            let most = LONGEST_CATCH.as_secs();
            return fail(
                400,
                format!("the areas of one request add up to at most {most} seconds; give each of them within"),
            );
        }
        self.act_in_parts(hub, jobs, &steps, &asker)
    }

    /// Whoever waits for what a step names keeps nobody else from the worker, least of all the owner with an order of their own. So
    /// what comes after such a wait is a part of its own. The same goes for every wait of a task in the background, and while
    /// somebody who goes first is at work in its app: it tries again, and does not stand in the way of the others meanwhile.
    ///
    /// What a step presses by itself as it comes is watched for from before the step that brings it about.
    fn act_in_parts(&self, hub: &Arc<Hub>, jobs: &mpsc::Sender<Job>, steps: &[Step], asker: &Asker) -> Did {
        let waits_here = |step: &Step| asker.is_background() && matches!(step.what, Do::Wait(_));
        let catches = |step: &Step| matches!(step.what, Do::Catch { .. });
        let _watch = if steps.iter().any(catches) { Some(self.watch(hub, asker)?) } else { None };
        let (mut rest, mut did, mut patience, mut comes) = (steps, Vec::new(), BEHIND, COMES);
        let (mut catching, mut since) = (None, None);
        while let Some(next) = rest.first() {
            let (catch, begins) = catch::comes_next(rest);
            let done = if let (true, Do::Wait(time)) = (waits_here(next), &next.what) {
                self.shared.pause(*time, asker).map(|()| vec![Outcome::of(By::Background, How::Done)])
            } else if catches(next) {
                let begun = catching.take().map_or_else(|| self.begin_to_catch(hub, next, since.take(), asker), Ok);
                let follows = catch::follows(&rest[1..]);
                let done = begun.and_then(|begun| self.catch((hub, jobs), next, begun, follows, asker));
                done.map(|(done, before)| {
                    since = before;
                    vec![done]
                })
            } else {
                self.come(next, &mut comes, asker).and_then(|next| {
                    // Only now, because what has come together with the thing that it names is not new.
                    if let (Some(0), Some(catch), None) = (begins, catch, &catching) {
                        catching = Some(self.begin_to_catch(hub, &rest[catch], None, asker)?);
                    }
                    let end = begins.filter(|begins| *begins > 0).or(catch).unwrap_or(rest.len());
                    let others = rest[1..end].iter().take_while(|step| !waits_here(step)).cloned();
                    let part: Vec<_> = [next].into_iter().chain(others).collect();
                    let care = &asker.care;
                    let (done, of) = (care.before + did.len(), care.before + steps.len());
                    let more = care.more || rest[part.len()..].iter().any(|step| !matches!(step.what, Do::Wait(_)));
                    // What comes of the step before is watched for already, and nobody waits until it is seen a second time.
                    let is_watched = begins == Some(0);
                    let care = Care {
                        before: done,
                        more: more && !is_watched,
                        of,
                        tells: care.tells && !is_watched,
                        loads: care.loads && part.len() == rest.len(),
                        ..care.clone()
                    };
                    let asked = Instant::now();
                    self.take_turn(asker, false)?;
                    comes = comes.saturating_sub(asked.elapsed());
                    self.submit(jobs, part, Asker { care, ..asker.clone() })
                })
            };
            let (more, trouble) = match done {
                Ok(more) => (more, None),
                Err(mut e) => (std::mem::take(&mut e.did), Some(e)),
            };
            if more.is_empty() {
                // The step that brings something about has yet to go out, so the watching begins anew before it does.
                catching = None;
            }
            rest = &rest[more.len().min(rest.len())..];
            did.extend(more);
            let Some(e) = trouble else { continue };
            if e.comes {
                // It is waited for above, and what the steps before it have opened comes with it.
                self.shared.scenes.waited(&asker.session);
                continue;
            }
            if !e.later || patience.is_zero() {
                return Err(ActError { did, ..e });
            }
            let time = STILL.min(patience);
            patience -= time;
            if let Err(e) = self.shared.pause(time, asker) {
                return Err(ActError { did, ..e });
            }
        }
        Ok(did)
    }

    /// Wait for what this step names, if that may still have to come. Then the step has its number. Nothing else of the same
    /// client is done meanwhile, because that would be too early.
    fn come(&self, step: &Step, left: &mut Duration, asker: &Asker) -> Result<Step, ActError> {
        let Some(within) = step.within() else { return Ok(step.clone()) };
        let shared = &self.shared;
        let doze = |time| shared.rest(time, asker, &self.owner);
        let done = self.alone(asker, || crate::quiet::comes(&self.elements, step, Some(within.min(*left)), doze))?;
        if done.is_err() && asker.is_an_answer() {
            shared.record.spoil();
        }
        let (step, waited) = done?;
        if !waited.is_zero() {
            shared.scenes.waited(&asker.session);
        }
        *left = left.saturating_sub(waited);
        Ok(step)
    }

    /// Wait for something in here, outside of the worker, while nothing else of the same client is done.
    fn alone<T>(&self, asker: &Asker, waits: impl FnOnce() -> T) -> Result<T, ActError> {
        let (shared, own) = (&self.shared, asker.clone());
        {
            let mut awaits = lock(&shared.awaits);
            if shared.is_at_work(asker, &awaits) {
                return fail(409, BUSY);
            }
            awaits.push(own.clone());
        }
        let done = waits();
        lock(&shared.awaits).retain(|one| !Arc::ptr_eq(&one.waits, &own.waits));
        Ok(done)
    }

    /// Hand the steps to the worker, whose turn it is, and wait for its answer.
    fn submit(&self, jobs: &mpsc::Sender<Job>, steps: Vec<Step>, asker: Asker) -> Did {
        let timeout = longest(&steps);
        let (reply, done) = mpsc::channel();
        if jobs.send(Job { steps, asker, reply }).is_err() {
            self.shared.busy.store(false, SeqCst);
            return fail(500, "the input worker stopped");
        }
        match done.recv_timeout(timeout) {
            Ok(result) => result,
            Err(mpsc::RecvTimeoutError::Timeout) => fail(500, "the input worker timed out"),
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                self.shared.busy.store(false, SeqCst);
                fail(500, "the input worker stopped")
            }
        }
    }

    /// Refused with 409 while another job of the same client is in flight; the one of somebody else is waited for. `is_alone`
    /// says that the client waits with this very step, so that it has no other one.
    fn take_turn(&self, asker: &Asker, is_alone: bool) -> Result<(), ActError> {
        let shared = &self.shared;
        let is_free = || shared.busy.compare_exchange(false, true, SeqCst, SeqCst).is_ok();
        let (began, waits_first) = (Instant::now(), usize::from(!asker.is_background()));
        shared.first.fetch_add(waits_first, SeqCst);
        let turn = loop {
            if let Err(e) = shared.wanted(asker) {
                break Err(e);
            }
            if !is_alone && shared.is_at_work(asker, &lock(&shared.awaits)) {
                break fail(409, BUSY);
            }
            if (waits_first > 0 || shared.first.load(SeqCst) == 0) && is_free() {
                *lock(&shared.holder) = Some(asker.clone());
                break Ok(());
            }
            if began.elapsed() >= TURN {
                break fail(409, BUSY);
            }
            shared.doze(TURN_CHECK, asker);
        };
        shared.first.fetch_sub(waits_first, SeqCst);
        turn
    }

    /// The owner lets an action that waits for their hands go on at once.
    pub fn resume(&self) -> Result<(), ActError> {
        if !self.shared.allowed(&self.owner) {
            return fail(403, OFF);
        }
        self.shared.go_on.store(self.shared.waiting.load(SeqCst), SeqCst);
        Ok(())
    }
}

#[cfg(test)]
pub mod tests {
    use super::driver::{DESKTOP, desktop};
    use super::*;
    use crate::App;
    use serde_json::json;
    use std::io::{Read, Write};
    use std::net::{SocketAddr, TcpListener, TcpStream};
    use std::thread;

    #[test]
    fn frame_pixels_map_onto_the_screen() {
        let sp = Space { origin: (100.0, 50.0), screen: (1920.0, 1080.0), image: (1280.0, 720.0) };
        assert_eq!(sp.point(640.0, 360.0).unwrap(), (1060.0, 590.0));
        assert_eq!(sp.point(0.0, 0.0).unwrap(), (100.0, 50.0));
        // The far edge lands on the last pixel, not one past it.
        assert_eq!(sp.point(1280.0, 720.0).unwrap(), (2019.0, 1129.0));
        assert!(sp.point(1281.0, 5.0).is_err());
    }

    #[test]
    fn a_zero_sized_image_is_refused_instead_of_aiming_at_a_corner() {
        for image in [(0.0, 720.0), (1280.0, 0.0), (0.0, 0.0)] {
            let sp = Space { origin: (0.0, 0.0), screen: (1920.0, 1080.0), image };
            assert!(sp.point(0.0, 0.0).is_err(), "{image:?}");
        }
    }

    #[test]
    fn actions_parse_from_the_documented_shapes() {
        let one = parse_items(&json!({"type": "click", "x": 10, "y": 20.5, "seq": 7, "w": 640, "h": 360})).unwrap();
        assert_eq!(one.len(), 1);
        assert_eq!((one[0].seq, one[0].w), (Some(7), Some(640)));
        let many = parse_items(&json!([
            {"type": "key", "key": "c", "modifiers": ["cmd"]},
            {"type": "drag", "from": [1, 2], "to": [3, 4]},
            {"type": "wait", "ms": 5},
        ]))
        .unwrap();
        assert_eq!(many.len(), 3);
        for bad in [
            json!({"type": "dance"}),
            json!({"type": "open_app"}),
            json!({"type": "open"}),
            json!({"type": "open", "url": "file:///etc/passwd"}),
            json!({"type": "open", "url": "javascript:alert(1)"}),
            json!({"type": "open", "url": "example.com"}),
            json!({"type": "open", "url": "https://"}),
            json!({"type": "open", "url": "https://example.com/a b"}),
            json!({"type": "open", "url": "https://google.com@example.com/"}),
            json!({"type": "open", "url": "https://example.com/", "path": "/tmp"}),
            json!({"type": "type", "text": "hi", "app": " "}),
            json!({"type": "click", "x": 1, "y": 1, "modifiers": ["hyper"]}),
            json!({"type": "click", "app": "Mail"}),
            json!({"type": "click", "x": 1}),
            json!({"type": "scroll", "y": 1}),
            json!({"type": "type", "text": "a", "x": 1}),
            json!({"type": "click", "x": 1, "y": 1, "within": 3}),
            json!({"type": "key", "key": "enter", "within": 3}),
            json!({"type": "click", "name": " ", "within": 3}),
            json!({"type": "click", "name": "Skip", "within": -1}),
            json!({"type": "click", "name": "Skip", "within": "soon"}),
            json!({"type": "click", "name": "Skip", "element": 3, "within": 3}),
        ] {
            assert_eq!(parse_items(&bad).err().map(|e| e.status), Some(400), "{bad}");
        }
        assert_eq!(parse_items(&json!([])).err().map(|e| e.status), Some(400));
        let many = |n| parse_items(&Value::Array(vec![json!({"type": "key", "key": "a"}); n])).map(|items| items.len());
        assert_eq!((many(100).unwrap(), many(101).err().map(|e| e.status)), (100, Some(400)));
    }

    #[test]
    fn input_is_refused_unless_enabled() {
        let input = Input::start(false, owner()).ok().unwrap();
        let hub = Hub::new();
        assert_eq!(act(&input, &hub, json!({"type": "wait", "ms": 1})).err().map(|e| e.status), Some(403));
        assert_eq!(input.state(), "disabled");
    }

    fn owner() -> Arc<Store> {
        Store::open(std::env::temp_dir().join("eyeline-no-such-settings.json")).unwrap()
    }

    pub fn published_frame(hub: &Hub, seq: u64) {
        use crate::hub::{ScreenGeom, TILES};
        let screen = ScreenGeom { x: 100, y: 50, width: 1920, height: 1080 };
        hub.publish(Frame {
            seq,
            width: 1280,
            height: 720,
            rgba: Vec::new(),
            tiles: Arc::from(vec![0u64; TILES]),
            screen,
        });
    }

    pub fn act_as(session: &str, input: &Input, hub: &Arc<Hub>, body: Value) -> Did {
        act_with(session, Care::default(), input, hub, body)
    }

    pub fn act_with(session: &str, care: Care, input: &Input, hub: &Arc<Hub>, body: Value) -> Did {
        let (session, waits) = (session.into(), Arc::new(|| true));
        let asker = Asker { session, task: Task::default(), waits, since: 0, care };
        input.act(hub, parse_items(&body).unwrap(), asker)
    }

    pub fn act(input: &Input, hub: &Arc<Hub>, body: Value) -> Did {
        act_as("", input, hub, body)
    }

    #[test]
    fn an_action_may_name_a_frame_older_than_the_history_keeps() {
        let _one_at_a_time = desktop(&[("TextEdit", 0..2020)]);
        let (hub, input) = (Hub::new(), Input::start(true, owner()).ok().unwrap());
        for seq in 1..=40 {
            published_frame(&hub, seq);
        }
        assert!(hub.meta(Some(1)).is_none(), "frame 1 must have left the history");
        act(&input, &hub, json!({"type": "move", "x": 640, "y": 360, "seq": 1})).unwrap();
        assert_eq!(lock(&DESKTOP).cursor, (1060, 590));
    }

    #[test]
    fn a_request_while_another_runs_is_refused_at_once_and_waits_are_capped() {
        let _one_at_a_time = desktop(&[("TextEdit", 0..2020)]);
        let (hub, input) = (Hub::new(), Arc::new(Input::start(true, owner()).ok().unwrap()));
        let slow = {
            let (hub, input) = (hub.clone(), input.clone());
            thread::spawn(move || act(&input, &hub, json!({"type": "wait", "ms": 400})))
        };
        while !input.shared.busy.load(SeqCst) {
            thread::yield_now();
        }
        let asked = std::time::Instant::now();
        let refused = act(&input, &hub, json!({"type": "wait", "ms": 1})).err().unwrap();
        assert_eq!((refused.status, refused.message.starts_with("busy")), (409, true));
        assert!(asked.elapsed() < Duration::from_millis(200), "refusing must not wait for the running job");
        slow.join().unwrap().unwrap();
        act(&input, &hub, json!({"type": "wait", "ms": 1})).expect("the worker is free again");

        let waits = |ms: &[u64]| {
            let actions: Vec<_> = ms.iter().map(|ms| json!({"type": "wait", "ms": ms})).collect();
            act(&input, &hub, Value::Array(actions)).err().map(|e| e.status)
        };
        assert_eq!(waits(&[MAX_WAIT_MS + 1]), Some(400));
        assert_eq!(waits(&[6_000, 5_000]), Some(400));
        assert_eq!(waits(&[u64::MAX, u64::MAX]), Some(400));
    }

    /// The first app has the keyboard. All of them have a window and take keys in the background.
    fn apps(names: &[&str]) -> std::sync::MutexGuard<'static, ()> {
        use crate::quiet::{Facts, Rect, desk::Part};
        let turn = desktop(&names.iter().map(|name| (*name, 0..2020)).collect::<Vec<_>>());
        let frame = Rect { x: 100.0, y: 50.0, w: 1900.0, h: 1000.0 };
        let window = |pid: usize| {
            let facts = Facts { role: "AXWindow".into(), label: names[pid - 1].into(), frame, ..Facts::default() };
            Part { pid: pid as u32, facts, ..Part::default() }
        };
        lock(&DESKTOP).parts = std::iter::once(Part::default()).chain((1..=names.len()).map(window)).collect();
        turn
    }

    fn act_for(task: &str, input: &Input, hub: &Arc<Hub>, body: Value) -> Did {
        let task = Task { id: task.into(), name: format!("Task {task}"), running: Some(vec!["a".into(), "b".into()]) };
        let asker = Asker { session: "eye-s".into(), task, waits: Arc::new(|| true), since: 0, care: Care::default() };
        input.act(hub, parse_items(&body).unwrap(), asker)
    }

    #[test]
    fn two_tasks_work_in_two_apps_at_once_and_neither_in_the_app_of_the_other() {
        let _one_at_a_time = apps(&["Mail", "Notes", "Paint"]);
        let (hub, input) = (Hub::new(), Arc::new(Input::start(true, owner()).ok().unwrap()));
        let key = |app: &str, key: &str| json!({"type": "key", "key": key, "app": app});
        let slow = thread::spawn({
            let (hub, input) = (hub.clone(), input.clone());
            let steps = json!([key("Notes", "a"), {"type": "wait", "ms": 600}, {"type": "key", "key": "b"}]);
            move || act_for("a", &input, &hub, steps)
        });
        when(|now| now.got.len() == 1);
        let asked = Instant::now();
        act_for("b", &input, &hub, key("Paint", "c")).unwrap();
        act_for("", &input, &hub, key("Mail", "d")).unwrap();
        assert!(asked.elapsed() < Duration::from_millis(500), "nobody waits for the wait of the other");
        for (me, app, has) in [("b", "Notes", "Task a"), ("", "Paint", "Task b"), ("a", "Mail", "your conversation")] {
            let refused = act_for(me, &input, &hub, key(app, "x")).unwrap_err();
            assert!(refused.status == 409 && refused.message.contains(has), "{refused:?}");
        }
        // Its last key names no app and goes on where it was.
        assert_eq!(slow.join().unwrap().unwrap().len(), 3);
        assert_eq!(
            lock(&DESKTOP).got,
            ["Notes got posted a", "Paint got posted c", "Mail got posted d", "Notes got posted b"]
        );
    }

    /// The second app shows this button from now on.
    fn shows_button(name: &str) {
        let mut now = lock(&DESKTOP);
        let mut button = now.parts[2].clone();
        (button.inside, button.can) = (2, &["AXPress"]);
        (button.facts.role, button.facts.label, button.facts.enabled) = ("AXButton".into(), name.into(), true);
        now.parts.push(button);
    }

    #[test]
    fn a_name_may_take_no_longer_than_there_is_time_for_and_all_of_a_request_share_that() {
        let _one_at_a_time = apps(&["Mail", "Notes"]);
        let (hub, input) = (Hub::new(), Input::start(true, owner()).ok().unwrap());
        let click = |name: &str| json!({"type": "click", "name": name, "within": 3600, "app": "Notes"});
        let long = parse_items(&click("Skip")).unwrap().remove(0).on_screen(&hub).unwrap();
        assert_eq!(long.within(), Some(COMES));
        // The first one takes a part of the time, and none is left for the third.
        let comes = thread::spawn(|| (sleep(COMES / 2), shows_button("Skip")));
        let began = Instant::now();
        let stop = act(&input, &hub, json!([click("Skip"), click("Next"), click("Last")])).unwrap_err();
        assert!((COMES..COMES * 5 / 4).contains(&began.elapsed()), "{:?} {}", began.elapsed(), stop.message);
        assert!(stop.did.len() == 1 && stop.message.contains("called \"Next\""), "{}", stop.message);
        comes.join().unwrap();
    }

    #[test]
    fn the_wait_for_its_turn_is_taken_off_the_time_for_a_name() {
        let _one_at_a_time = apps(&["Mail", "Notes"]);
        let (hub, input) = (Hub::new(), Arc::new(Input::start(true, owner()).ok().unwrap()));
        let first = thread::spawn({
            let (hub, input) = (hub.clone(), input.clone());
            move || act_as("other", &input, &hub, json!({"type": "wait", "ms": COMES.as_millis() as u64 / 2}))
        });
        while !input.shared.busy.load(SeqCst) {
            thread::yield_now();
        }
        let began = Instant::now();
        let key = json!({"type": "key", "key": "a", "app": "Notes"});
        let skip = json!({"type": "click", "name": "Skip", "within": 20, "app": "Notes"});
        let stop = act(&input, &hub, json!([key, skip])).unwrap_err();
        assert!(stop.did.len() == 1 && stop.message.contains("called \"Skip\""), "{}", stop.message);
        assert!((COMES..COMES * 5 / 4).contains(&began.elapsed()), "{:?}", began.elapsed());
        first.join().unwrap().unwrap();
    }

    #[test]
    fn while_the_ai_waits_for_a_name_what_the_owner_orders_themselves_is_done_at_once() {
        let _one_at_a_time = apps(&["Mail", "Notes"]);
        let (hub, input) = (Hub::new(), Arc::new(Input::start(true, owner()).ok().unwrap()));
        let key = |app: &str, key: &str| json!({"type": "key", "key": key, "app": app});
        let skip = json!({"type": "click", "name": "Skip", "within": 1.8, "app": "Notes"});
        let begins = |steps: Value| {
            let (hub, input) = (hub.clone(), input.clone());
            thread::spawn(move || (act_for("", &input, &hub, steps), Instant::now()))
        };
        // It waits as the first step and also in the middle.
        for steps in [json!([skip, key("Notes", "b")]), json!([key("Notes", "a"), skip, key("Notes", "b")])] {
            let (many, before) = (steps.as_array().unwrap().len(), steps.as_array().unwrap().len() - 2);
            let waits = begins(steps);
            when(|now| now.got.len() == before);
            sleep(Duration::from_millis(100));
            let asked = Instant::now();
            act_as(BAR_SESSION, &input, &hub, key("Mail", "c")).unwrap();
            assert!(asked.elapsed() < Duration::from_millis(200), "{:?}", asked.elapsed());
            // Something else of the same AI would be done too early.
            let refused = act_for("", &input, &hub, key("Notes", "d")).unwrap_err();
            assert!(refused.message.starts_with("busy"), "{}", refused.message);
            let refused =
                act_for("", &input, &hub, json!({"type": "click", "name": "Skip", "within": 1, "app": "Notes"}));
            assert!(refused.unwrap_err().message.starts_with("busy"));
            shows_button("Skip");
            assert_eq!(waits.join().unwrap().0.map_err(|e| e.message).unwrap().len(), many);
            let mut now = lock(&DESKTOP);
            let got = std::mem::take(&mut now.got);
            assert_eq!(got[before..], ["Mail got posted c", "Notes got AXPress \"Skip\"", "Notes got posted b"]);
            now.parts.truncate(3);
        }
        // An eye that hears something new can end what goes on without forbidding what comes next.
        let waits = begins(json!([skip, key("Notes", "b")]));
        sleep(Duration::from_millis(150));
        let since = Instant::now();
        input.halt(Some(""));
        input.lift(Some(""));
        let (told, at) = waits.join().unwrap();
        assert!(told.unwrap_err().message == STOPPED && at - since < Duration::from_millis(100), "{:?}", at - since);
        act_for("", &input, &hub, key("Notes", "e")).unwrap();
        assert_eq!(lock(&DESKTOP).got, ["Notes got posted e"]);
    }

    #[test]
    fn a_name_that_is_waited_for_can_be_learnt_like_any_other() {
        let _one_at_a_time = apps(&["Mail", "Notes"]);
        let (hub, input) = (Hub::new(), Input::start(true, owner()).ok().unwrap());
        let skip = json!({"type": "click", "name": "Skip", "within": 1, "app": "Notes"});
        let key = json!({"type": "key", "key": "a", "app": "Notes"});
        input.record().begin(Some("skip it".into()), None);
        let comes = thread::spawn(|| (sleep(Duration::from_millis(200)), shows_button("Skip")));
        act_for("", &input, &hub, json!([key, skip])).unwrap();
        comes.join().unwrap();
        let (seen, _) = input.record().take("skip it").expect("nothing went wrong");
        let on = seen[1].on.as_ref().map(|on| (on.role, on.label.as_str()));
        assert_eq!((seen.len(), seen[1].step.within(), on), (2, Some(COMES / 2), Some(("button", "Skip"))));
        // It never comes, so there is nothing to learn.
        lock(&DESKTOP).parts.truncate(3);
        input.record().begin(Some("skip this too".into()), None);
        act_for("", &input, &hub, json!([key, {"type": "click", "name": "Skip", "within": 0.1, "app": "Notes"}]))
            .unwrap_err();
        assert!(input.record().take("skip this too").is_none());
    }

    #[test]
    fn while_a_task_in_the_background_waits_for_a_name_the_others_go_on() {
        let _one_at_a_time = apps(&["Mail", "Notes"]);
        let file = crate::settings::tests::temp("waits-behind");
        let owner = Store::open(file.clone()).unwrap();
        let (hub, input) = (Hub::new(), Arc::new(Input::start(true, owner.clone()).ok().unwrap()));
        let key = |app: &str, key: &str| json!({"type": "key", "key": key, "app": app});
        let skip = json!({"type": "click", "name": "Skip", "within": 1.5, "app": "Notes"});
        let begins = |steps: Value| {
            let (hub, input) = (hub.clone(), input.clone());
            thread::spawn(move || (act_for("a", &input, &hub, steps), Instant::now()))
        };
        let waits = begins(json!([key("Notes", "a"), skip, {"type": "key", "key": "b"}]));
        when(|now| now.got.len() == 1);
        let asked = Instant::now();
        act_for("", &input, &hub, key("Mail", "c")).unwrap();
        assert!(asked.elapsed() < Duration::from_millis(200), "{:?}", asked.elapsed());
        sleep(Duration::from_millis(200));
        shows_button("Skip");
        assert_eq!(waits.join().unwrap().0.map_err(|e| e.message).unwrap().len(), 3);
        let got = ["Notes got posted a", "Mail got posted c", "Notes got AXPress \"Skip\"", "Notes got posted b"];
        assert_eq!(lock(&DESKTOP).got, got);
        // It ends at once with its own stop, and nobody looks into a window while Eyeline is paused.
        lock(&DESKTOP).parts.truncate(3);
        for says in [STOPPED, "paused"] {
            let waits = begins(skip.clone());
            sleep(Duration::from_millis(150));
            let since = Instant::now();
            if says == STOPPED {
                input.halt(Some("a"));
            } else {
                owner.update(|s| s.paused = true).unwrap();
            }
            let (told, at) = waits.join().unwrap();
            let told = told.unwrap_err().message;
            assert!(told.contains(says) && at - since < Duration::from_millis(150), "{told} {:?}", at - since);
            input.lift(Some("a"));
        }
        std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
    }

    #[test]
    fn whoever_comes_second_waits_for_its_turn() {
        let _one_at_a_time = apps(&["Mail", "Notes"]);
        let (hub, input) = (Hub::new(), Arc::new(Input::start(true, owner()).ok().unwrap()));
        let first = thread::spawn({
            let (hub, input) = (hub.clone(), input.clone());
            move || {
                act_for(
                    "",
                    &input,
                    &hub,
                    json!([{"type": "wait", "ms": 200}, {"type": "key", "key": "a", "app": "Mail"}]),
                )
            }
        });
        while !input.shared.busy.load(SeqCst) {
            thread::yield_now();
        }
        act_for("a", &input, &hub, json!({"type": "key", "key": "b", "app": "Notes"})).unwrap();
        first.join().unwrap().unwrap();
        assert_eq!(lock(&DESKTOP).got, ["Mail got posted a", "Notes got posted b"]);
    }

    #[test]
    fn a_task_in_the_background_never_gets_the_real_mouse_or_brings_an_app_forward() {
        let _one_at_a_time = apps(&["Mail", "Paint"]);
        let (hub, input) = (Hub::new(), Input::start(true, owner()).ok().unwrap());
        published_frame(&hub, 1);
        for body in [
            json!({"type": "key", "key": "a", "app": "Paint", "mode": "mouse"}),
            json!({"type": "click", "x": 1000, "y": 9, "app": "Paint", "mode": "mouse"}),
            json!({"type": "click", "x": 1000, "y": 9, "app": "Paint"}),
            json!({"type": "drag", "from": [1000, 9], "to": [1100, 9], "app": "Paint"}),
            json!({"type": "move", "x": 1000, "y": 9}),
        ] {
            let refused = act_for("a", &input, &hub, body.clone()).unwrap_err();
            assert!(refused.status == 409 && refused.message.contains("no real mouse"), "{body}: {refused:?}");
        }
        act_for("a", &input, &hub, json!({"type": "open_app", "app": "Paint", "front": true})).unwrap();
        let now = lock(&DESKTOP);
        assert!(now.got.is_empty() && now.cursor == (0, 0) && now.keyboard == Some(1), "{:?}", now.got);
    }

    #[test]
    fn a_task_waits_for_the_owner_in_its_app_and_the_others_go_on_meanwhile() {
        let _one_at_a_time = apps(&["Mail", "Notes"]);
        let (hub, input) = (Hub::new(), Arc::new(Input::start(true, owner()).ok().unwrap()));
        lock(&DESKTOP).owner_busy = true;
        // The owner types in Mail.
        let waits = thread::spawn({
            let (hub, input) = (hub.clone(), input.clone());
            move || act_for("a", &input, &hub, json!({"type": "key", "key": "a", "app": "Mail"}))
        });
        sleep(Duration::from_millis(50));
        let asked = Instant::now();
        act_for("b", &input, &hub, json!({"type": "key", "key": "b", "app": "Notes"})).unwrap();
        assert!(asked.elapsed() < Duration::from_millis(300) && input.state() == "agent");
        assert_eq!(lock(&DESKTOP).got, ["Notes got posted b"]);
        lock(&DESKTOP).owner_busy = false;
        waits.join().unwrap().unwrap();
        assert_eq!(lock(&DESKTOP).got, ["Notes got posted b", "Mail got posted a"]);
        lock(&DESKTOP).owner_busy = true;
        let refused = act_for("a", &input, &hub, json!({"type": "key", "key": "a", "app": "Mail"})).unwrap_err();
        assert!(refused.message.contains("the whole time"), "{refused:?}");
    }

    /// The desktop once it is as `ready` says, or a failed test.
    fn when(ready: impl Fn(&super::driver::Desktop) -> bool) {
        let began = Instant::now();
        while !ready(&lock(&DESKTOP)) {
            assert!(began.elapsed() < Duration::from_secs(2), "it never came to that");
            sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn the_real_mouse_waits_until_the_owners_hands_are_still_and_then_goes_on_by_itself() {
        let _one_at_a_time = desktop(&[("Paint", 0..2020)]);
        let (hub, input) = (Hub::new(), Arc::new(Input::start(true, owner()).ok().unwrap()));
        published_frame(&hub, 1);
        (lock(&DESKTOP).owner_busy, lock(&DESKTOP).cursor) = (true, (700, 500));
        let click = thread::spawn({
            let (hub, input) = (hub.clone(), input.clone());
            move || act(&input, &hub, json!({"type": "click", "x": 640, "y": 360}))
        });
        while input.state() != "human" {
            thread::yield_now();
        }
        assert!(lock(&DESKTOP).got.is_empty(), "nothing is clicked while the owner works");
        assert_eq!(input.human_epoch(), 1);
        (lock(&DESKTOP).cursor, lock(&DESKTOP).owner_busy) = ((800, 510), false);
        let did = click.join().unwrap().unwrap();
        assert_eq!(did, [Outcome::of(By::Mouse, How::Sent)]);
        assert_eq!(lock(&DESKTOP).got.len(), 2);
        assert_eq!((input.state(), lock(&DESKTOP).cursor), ("agent", (800, 510)), "back where the owner left it");
    }

    #[test]
    fn an_owner_who_works_on_is_left_alone_and_the_next_request_begins_as_soon_as_they_stop() {
        let _one_at_a_time = desktop(&[("Paint", 0..2020)]);
        let (hub, input) = (Hub::new(), Input::start(true, owner()).ok().unwrap());
        published_frame(&hub, 1);
        let click = json!({"type": "click", "x": 640, "y": 360});
        lock(&DESKTOP).owner_busy = true;
        let refused = act(&input, &hub, click.clone()).unwrap_err();
        assert_eq!((refused.status, refused.message.contains("the whole time")), (409, true), "{refused:?}");
        assert!(lock(&DESKTOP).got.is_empty() && lock(&DESKTOP).cursor == (0, 0));
        lock(&DESKTOP).owner_busy = false;
        act(&input, &hub, click).unwrap();
    }

    #[test]
    fn the_owner_can_let_a_waiting_action_go_on_at_once() {
        let _one_at_a_time = desktop(&[("Paint", 0..2020)]);
        let (hub, input) = (Hub::new(), Arc::new(Input::start(true, owner()).ok().unwrap()));
        lock(&DESKTOP).owner_busy = true;
        let key = thread::spawn({
            let input = input.clone();
            move || act(&input, &hub, json!({"type": "key", "key": "b", "app": "Paint", "mode": "mouse"}))
        });
        while input.state() != "human" {
            thread::yield_now();
        }
        input.resume().unwrap();
        key.join().unwrap().unwrap();
        when(|now| now.got == ["Paint got b"]);
    }

    /// A real server whose clients may act, on the fake desktop.
    pub fn served(name: &str) -> (Arc<App>, SocketAddr) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let mut app = App::for_test(crate::settings::tests::temp(name), &addr.to_string());
        app.input = Input::start(true, app.settings.clone()).ok().unwrap();
        let app = Arc::new(app);
        let serving = app.clone();
        thread::spawn(move || crate::server::serve(serving, listener));
        (app, addr)
    }

    fn post(addr: SocketAddr, headers: &str, body: &Value) -> TcpStream {
        let mut s = TcpStream::connect(addr).unwrap();
        let body = body.to_string();
        let head = format!("POST /act HTTP/1.1\r\nAuthorization: Bearer client-token\r\n{headers}");
        s.write_all(format!("{head}Content-Length: {}\r\n\r\n{body}", body.len()).as_bytes()).unwrap();
        s
    }

    /// The eye gives up what it waits for as soon as they say something else, and that is no other work that goes on.
    #[test]
    fn an_order_right_after_one_that_was_given_up_is_carried_out() {
        let _one_at_a_time = apps(&["Mail", "Notes"]);
        let (_app, addr) = served("given-up");
        let bar = "X-Eyeline-Session: bar\r\n";
        for after in [0, 5, 20, 40] {
            let waits = json!({"actions": [{"type": "click", "name": "Skip", "within": 8, "app": "Notes"}]});
            let waits = post(addr, bar, &waits);
            sleep(Duration::from_millis(230));
            waits.shutdown(std::net::Shutdown::Both).unwrap();
            drop(waits);
            sleep(Duration::from_millis(after));
            let reply = acts(addr, bar, &json!({"type": "key", "key": "a", "app": "Mail"}));
            assert!(reply.contains("\"ok\":true"), "{after} ms after it: {reply}");
        }
    }

    #[test]
    fn whoever_hangs_up_gets_nothing_more_done() {
        let _one_at_a_time = desktop(&[("Editor", 0..2020)]);
        let (app, addr) = served("hang-up");
        let post = |body: &Value| post(addr, "", body);
        let stream = |body: &Value| {
            let url = format!("ws://{addr}/stream?token=client-token");
            let to = TcpStream::connect(addr).unwrap();
            // Else Linux keeps a goodbye back until what was sent before it has been confirmed.
            to.set_nodelay(true).unwrap();
            let (mut ws, _) = tungstenite::client(url, to).unwrap();
            ws.send(json!({"op": "act", "id": 1, "actions": body}).to_string().into()).unwrap();
            ws
        };
        let first_only = |what: &str| {
            let began = Instant::now();
            while lock(&DESKTOP).got.is_empty() || app.input.shared.busy.load(SeqCst) {
                assert!(began.elapsed() < Duration::from_secs(1), "{what}: it goes on");
                sleep(Duration::from_millis(5));
            }
            let got = std::mem::take(&mut lock(&DESKTOP).got);
            assert_eq!(got.len(), 1, "{what}: {got:?}");
        };
        let at_the_first_key = |f: Box<dyn FnOnce() + Send>| lock(&DESKTOP).next = Some(Box::new(move |_| f()));
        // Sent once the desktop is ready to take the client away, so that nothing happens before that.
        let keys = json!([{"type": "key", "key": "a", "app": "Editor"}, {"type": "key", "key": "b"}]);
        let wait = json!([{"type": "key", "key": "a", "app": "Editor"}, {"type": "wait", "ms": 5000}]);
        let text = json!([{"type": "type", "text": "long text ".repeat(100), "app": "Editor"}]);
        for body in [&keys, &wait, &text] {
            let (client, gone) = mpsc::channel::<TcpStream>();
            at_the_first_key(Box::new(move || drop(gone.recv())));
            client.send(post(body)).unwrap();
            first_only(&format!("POST {body}"));

            let (client, gone) = mpsc::channel::<tungstenite::WebSocket<TcpStream>>();
            at_the_first_key(Box::new(move || drop(gone.recv())));
            client.send(stream(body)).unwrap();
            first_only(&format!("WebSocket {body}"));

            // Saying goodbye is enough: the client then waits for eyeline to end the connection.
            let (client, leaving) = mpsc::channel::<tungstenite::WebSocket<TcpStream>>();
            let (left, still_open) = mpsc::channel();
            at_the_first_key(Box::new(move || {
                let mut ws = leaving.recv().unwrap();
                ws.close(None).unwrap();
                left.send(ws).unwrap();
            }));
            client.send(stream(body)).unwrap();
            first_only(&format!("WebSocket goodbye {body}"));
            drop(still_open);
        }

        let mut reply = String::new();
        post(&keys).read_to_string(&mut reply).unwrap();
        assert!(reply.starts_with("HTTP/1.1 200 "), "{reply}");
        assert_eq!(lock(&DESKTOP).got, ["Editor got a", "Editor got b"], "whoever waits gets it all");
    }

    pub fn asked(addr: SocketAddr, method: &str, path: &str, headers: &str, body: &str) -> String {
        let mut s = TcpStream::connect(addr).unwrap();
        let head = format!("{method} {path} HTTP/1.1\r\n{headers}Content-Length: {}\r\n\r\n{body}", body.len());
        s.write_all(head.as_bytes()).unwrap();
        let mut reply = String::new();
        s.read_to_string(&mut reply).unwrap();
        reply
    }

    pub const TOKEN: &str = "Authorization: Bearer client-token\r\n";
    /// The AI in the eye.
    const OF_THE_EYE: &str = "X-Eyeline-Session: eye-1\r\n";

    /// Act as this client, and give back the whole answer.
    pub fn acts(addr: SocketAddr, session: &str, body: &Value) -> String {
        let mut reply = String::new();
        post(addr, session, body).read_to_string(&mut reply).unwrap();
        reply
    }

    /// What the eye sends, and the answer.
    fn halt(addr: SocketAddr, body: &str) {
        let reply = asked(addr, "POST", "/halt", TOKEN, body);
        assert!(reply.starts_with("HTTP/1.1 200 "), "{reply}");
    }

    /// How long after `since` something still happened on the desktop. Whoever goes on after a pause is noticed too.
    fn last_change(since: Instant) -> Duration {
        let look = || {
            let now = lock(&DESKTOP);
            (now.got.len(), now.cursor)
        };
        let (mut last, mut seen) = (Duration::ZERO, look());
        while since.elapsed() < Duration::from_millis(350) {
            let now = look();
            if now != seen {
                (last, seen) = (since.elapsed(), now);
            }
            sleep(Duration::from_micros(300));
        }
        last
    }

    #[test]
    fn a_stop_ends_what_is_going_on_at_once() {
        let _one_at_a_time = desktop(&[("Editor", 0..2020)]);
        let (app, addr) = served("halt");
        published_frame(&app.hub, 1);
        let ten: Vec<Value> = (0..10).map(|_| json!({"type": "key", "key": "a", "app": "Editor"})).collect();
        let clicks: Vec<Value> =
            (0..10).map(|i| json!({"type": "click", "x": 100 + i, "y": 9, "app": "Editor"})).collect();
        let text = json!([{"type": "type", "text": "long text ".repeat(100), "app": "Editor"}]);
        let drags: Vec<Value> = (0..5)
            .map(|_| json!({"type": "drag", "from": [100, 9], "to": [900, 300], "modifiers": ["shift"]}))
            .collect();
        for (what, body, begun) in [
            ("ten keys", json!(ten), 3),
            ("ten clicks", json!(clicks), 6),
            ("a long text", text, 9),
            ("drags", json!(drags), 3),
        ] {
            let mut client = post(addr, OF_THE_EYE, &body);
            when(|now| now.got.len() >= begun);
            let since = Instant::now();
            halt(addr, "");
            let answered = since.elapsed();
            let last = last_change(since);
            println!("{what}: the answer came after {answered:?}, the last thing happened {last:?} after the request");
            // Much is going on beside it when all tests run.
            assert!(last < Duration::from_millis(150), "{what}: {last:?}");
            let mut reply = String::new();
            client.read_to_string(&mut reply).unwrap();
            assert!(reply.starts_with("HTTP/1.1 409 ") && reply.contains(STOPPED), "{what}: {reply}");
            let got = std::mem::take(&mut lock(&DESKTOP).got);
            let count = |what: &str| got.iter().filter(|line| line.contains(what)).count();
            assert_eq!(count("press"), count("release"), "{what}: {got:?}");
            if what == "a long text" {
                assert!(reply.contains("characters were typed)") && got.len() < 40, "{reply}");
            }

            let next = json!({"type": "key", "key": "b", "app": "Editor"});
            let refused = acts(addr, OF_THE_EYE, &next);
            assert!(refused.starts_with("HTTP/1.1 409 ") && refused.contains(STOPPED), "{refused}");
            assert!(lock(&DESKTOP).got.is_empty());
            halt(addr, r#"{"off": true}"#);
            assert!(acts(addr, OF_THE_EYE, &next).starts_with("HTTP/1.1 200 "));
            // Shift was let go too.
            assert_eq!(std::mem::take(&mut lock(&DESKTOP).got), ["Editor got b"], "{what}");
        }
    }

    #[test]
    fn a_stop_in_the_middle_of_a_drag_lets_the_button_go_where_it_is() {
        let _one_at_a_time = desktop(&[("Paint", 0..2020)]);
        let (hub, input) = (Hub::new(), Arc::new(Input::start(true, owner()).ok().unwrap()));
        published_frame(&hub, 1);
        lock(&DESKTOP).cursor = (300, 300);
        let stop = input.clone();
        lock(&DESKTOP).next = Some(Box::new(move |_| stop.halt(None)));
        let drag = json!({"type": "drag", "from": [0, 0], "to": [1200, 0], "modifiers": ["alt"]});
        let refused = act(&input, &hub, json!([drag, {"type": "key", "key": "a"}])).unwrap_err();
        assert_eq!((refused.message.as_str(), refused.did.len()), (STOPPED, 0));
        sleep(Duration::from_millis(100));
        let now = lock(&DESKTOP);
        assert_eq!(now.got, ["Paint got Alt+Left press 1", "Paint got Alt+Left release 1"]);
        assert_eq!(now.cursor, (100, 50), "it neither goes on nor back");
    }

    #[test]
    fn a_stop_ends_the_wait_for_the_owners_hands_and_everything_that_waits_behind_it() {
        let _one_at_a_time = desktop(&[("Paint", 0..2020)]);
        let (hub, input) = (Hub::new(), Arc::new(Input::start(true, owner()).ok().unwrap()));
        lock(&DESKTOP).owner_busy = true;
        let begin = |session: &'static str| {
            let (hub, input) = (hub.clone(), input.clone());
            let key = json!({"type": "key", "key": "b", "app": "Paint", "mode": "mouse"});
            thread::spawn(move || (act_as(session, &input, &hub, key).unwrap_err().message, Instant::now()))
        };
        let first = begin("one");
        while input.state() != "human" {
            thread::yield_now();
        }
        let behind = [begin("two"), begin("three")];
        sleep(Duration::from_millis(30));
        let since = Instant::now();
        input.halt(None);
        for waits in [first].into_iter().chain(behind) {
            let (told, at) = waits.join().unwrap();
            assert_eq!(told, STOPPED);
            println!("whoever waited heard of it after {:?}", at - since);
            assert!(at - since < Duration::from_millis(150), "{:?}", at - since);
        }
        lock(&DESKTOP).owner_busy = false;
        input.lift(None);
        sleep(Duration::from_millis(50));
        assert!(lock(&DESKTOP).got.is_empty() && input.state() == "agent", "none of it is done later");
    }

    #[test]
    fn one_task_is_stopped_and_the_others_go_on() {
        let _one_at_a_time = apps(&["Mail", "Notes", "Paint"]);
        let (hub, input) = (Hub::new(), Arc::new(Input::start(true, owner()).ok().unwrap()));
        let begin = |task: &'static str, app: &str| {
            let (hub, input) = (hub.clone(), input.clone());
            let key = |key: &str| json!({"type": "key", "key": key, "app": app});
            let steps = json!([key("a"), {"type": "wait", "ms": 300}, key("b")]);
            thread::spawn(move || act_for(task, &input, &hub, steps))
        };
        let (a, b) = (begin("a", "Notes"), begin("b", "Paint"));
        when(|now| now.got.len() == 2);
        input.halt(Some("a"));
        let refused = a.join().unwrap().unwrap_err();
        assert_eq!((refused.message.as_str(), refused.did.len()), (STOPPED, 1));
        assert_eq!(b.join().unwrap().unwrap().len(), 3);
        act_for("", &input, &hub, json!({"type": "key", "key": "c", "app": "Mail"})).unwrap();
        // What the user says next is not meant for that task, unless it is named.
        input.lift(None);
        let key = json!({"type": "key", "key": "d", "app": "Notes"});
        assert_eq!(act_for("a", &input, &hub, key.clone()).unwrap_err().message, STOPPED);
        input.lift(Some("a"));
        act_for("a", &input, &hub, key).unwrap();
        let got = &lock(&DESKTOP).got;
        assert!(!got.contains(&"Notes got posted b".into()) && got.contains(&"Paint got posted b".into()), "{got:?}");
    }

    #[test]
    fn a_plain_stop_ends_the_conversation_and_not_what_goes_on_in_the_background() {
        let _one_at_a_time = apps(&["Mail", "Notes"]);
        let (hub, input) = (Hub::new(), Arc::new(Input::start(true, owner()).ok().unwrap()));
        let begin = |task: &'static str, app: &str| {
            let (hub, input) = (hub.clone(), input.clone());
            let key = |key: &str| json!({"type": "key", "key": key, "app": app});
            let steps = json!([key("a"), {"type": "wait", "ms": 300}, key("b")]);
            thread::spawn(move || act_for(task, &input, &hub, steps))
        };
        let behind = begin("a", "Notes");
        when(|now| now.got.len() == 1);
        let talk = begin("", "Mail");
        when(|now| now.got.len() == 2);
        input.halt(Some(""));
        assert_eq!(talk.join().unwrap().unwrap_err().message, STOPPED);
        assert_eq!(behind.join().unwrap().unwrap().len(), 3);
        let key = json!({"type": "key", "key": "c", "app": "Mail"});
        assert_eq!(act_for("", &input, &hub, key.clone()).unwrap_err().message, STOPPED);
        input.lift(Some(""));
        act_for("", &input, &hub, key).unwrap();
        assert_eq!(lock(&DESKTOP).got.last().unwrap(), "Mail got posted c");
    }

    #[test]
    fn a_stop_ends_what_another_program_does_and_does_not_lock_it_out() {
        let _one_at_a_time = desktop(&[("Editor", 0..2020)]);
        let (_, addr) = served("halt-others");
        let (claude, bar) = ("X-Eyeline-Session: claude\r\n", "X-Eyeline-Session: bar\r\n");
        let key = json!({"type": "key", "key": "b", "app": "Editor"});
        for other in [claude, ""] {
            let mut client = post(addr, other, &json!([key, {"type": "wait", "ms": 3000}, key]));
            when(|now| !now.got.is_empty());
            halt(addr, "");
            let mut reply = String::new();
            client.read_to_string(&mut reply).unwrap();
            assert!(reply.starts_with("HTTP/1.1 409 ") && reply.contains(STOPPED), "{reply}");
            assert_eq!(std::mem::take(&mut lock(&DESKTOP).got).len(), 1);
            assert!(acts(addr, other, &key).starts_with("HTTP/1.1 200 "), "nobody there could take it back");
            for held in [OF_THE_EYE, bar] {
                assert!(acts(addr, held, &key).contains(STOPPED), "{held}");
            }
            halt(addr, r#"{"off": true}"#);
            lock(&DESKTOP).got.clear();
        }
    }

    #[test]
    fn a_new_eye_is_free_and_an_ai_that_was_still_thinking_is_not() {
        let _one_at_a_time = desktop(&[("Editor", 0..2020)]);
        let (_, addr) = served("halt-new-eye");
        let key = json!({"type": "key", "key": "b", "app": "Editor"});
        let begins = |session: &str| asked(addr, "GET", "/halt?new=1", &format!("{TOKEN}{session}"), "");
        begins(OF_THE_EYE);
        halt(addr, "");
        halt(addr, r#"{"task": ""}"#);
        // Its first action comes after the stop, which it does not know of yet.
        assert!(acts(addr, OF_THE_EYE, &key).contains(STOPPED));
        assert!(acts(addr, "X-Eyeline-Session: bar\r\n", &key).contains(STOPPED));
        // That eye is gone, and another one has started its AI.
        let new = "X-Eyeline-Session: eye-2\r\n";
        assert!(acts(addr, new, &key).contains(STOPPED), "nobody has said that it is new");
        begins(new);
        for free in [new, "X-Eyeline-Session: bar\r\n"] {
            assert!(acts(addr, free, &key).starts_with("HTTP/1.1 200 "), "{free}");
        }
        assert!(acts(addr, OF_THE_EYE, &key).contains(STOPPED));
        halt(addr, r#"{"task": ""}"#);
        assert!(acts(addr, new, &key).contains(STOPPED), "the next stop is for it");
    }

    #[test]
    fn a_stop_right_after_the_next_order_ends_that_one_and_the_first_one_too() {
        let _one_at_a_time = desktop(&[("Editor", 0..2020)]);
        let (_, addr) = served("halt-order");
        let key = |key: &str| json!({"type": "key", "key": key, "app": "Editor"});
        let list = |name: &str| Value::Array((0..10).map(|_| key(name)).collect());
        let (mut longest, mut latest, mut begun) = (Duration::ZERO, Duration::ZERO, 0);
        for round in 0..20 {
            let mut first = post(addr, OF_THE_EYE, &list("first"));
            when(|now| now.got.len() > round % 3);
            let since = Instant::now();
            halt(addr, "");
            let before = lock(&DESKTOP).got.len();
            halt(addr, r#"{"off": true}"#);
            halt(addr, r#"{"task": "", "off": true}"#);
            let mut next = post(addr, OF_THE_EYE, &list("next"));
            sleep(Duration::from_millis([0, 2, 8, 30][round % 4]));
            let last = Instant::now();
            halt(addr, r#"{"task": ""}"#);
            longest = longest.max(since.elapsed());
            latest = latest.max(last_change(last));
            for (what, client) in [("first", &mut first), ("next", &mut next)] {
                let mut reply = String::new();
                client.read_to_string(&mut reply).unwrap();
                assert!(reply.starts_with("HTTP/1.1 409 ") && reply.contains(STOPPED), "{round}, {what}: {reply}");
            }
            assert!(acts(addr, OF_THE_EYE, &key("late")).contains(STOPPED), "{round}");
            let got = std::mem::take(&mut lock(&DESKTOP).got);
            let of_the_first = got.iter().filter(|line| line.ends_with("first")).count();
            // The key that was just on its way may come after the stop, but none after that.
            assert!(of_the_first <= before + 1, "{round}: {got:?}");
            let of_the_next = got.len() - of_the_first;
            assert!(of_the_next < 4 && !got.iter().any(|line| line.ends_with("late")), "{round}: {got:?}");
            begun += usize::from(of_the_next > 0);
            halt(addr, r#"{"task": "", "off": true}"#);
        }
        println!(
            "all four within {longest:?}; the last thing at most {latest:?} after the last stop; {begun} of 20 had begun"
        );
        assert!(latest < Duration::from_millis(150) && begun > 0);
        assert!(acts(addr, OF_THE_EYE, &key("free")).starts_with("HTTP/1.1 200 "));
    }

    #[test]
    fn taking_a_stop_back_allows_nothing_that_was_not_allowed_before() {
        let _one_at_a_time = desktop(&[("Paint", 0..2020)]);
        let owner = owner();
        let (hub, input) = (Hub::new(), Input::start(false, owner.clone()).ok().unwrap());
        let status = |input: &Input| act(input, &hub, json!({"type": "wait", "ms": 1})).err().map(|e| e.status);
        input.lift(None);
        assert_eq!((status(&input), input.state()), (Some(403), "disabled"));
        input.halt(None);
        input.lift(None);
        assert_eq!((status(&input), input.state()), (Some(403), "disabled"));

        let (app, addr) = served("halt-paused");
        app.settings.update(|s| s.paused = true).unwrap();
        halt(addr, "");
        halt(addr, r#"{"off": true}"#);
        let key = json!({"type": "key", "key": "a", "app": "Paint"}).to_string();
        let refused = asked(addr, "POST", "/act", TOKEN, &key);
        assert!(refused.starts_with("HTTP/1.1 403 ") && refused.contains("paused"), "{refused}");
        app.settings.update(|s| s.paused = false).unwrap();
        lock(&DESKTOP).password_field = true;
        let refused = asked(addr, "POST", "/act", TOKEN, &key);
        assert!(refused.contains("password field") && lock(&DESKTOP).got.is_empty(), "{refused}");
    }

    #[test]
    fn a_stop_needs_the_token_and_gets_through_however_many_clients_there_are() {
        let _one_at_a_time = desktop(&[("Paint", 0..2020)]);
        let (app, addr) = served("halt-clients");
        for headers in ["", "Authorization: Bearer wrong\r\n", &format!("{TOKEN}Origin: http://a.example\r\n")] {
            let reply = asked(addr, "POST", "/halt", headers, "");
            assert!(reply.starts_with("HTTP/1.1 401 ") || reply.starts_with("HTTP/1.1 403 "), "{reply}");
        }
        assert!(asked(addr, "POST", "/halt", TOKEN, "[stop").starts_with("HTTP/1.1 400 "));
        assert!(!app.input.is_halted());
        app.clients.store(64, SeqCst);
        assert!(asked(addr, "GET", "/health", TOKEN, "").starts_with("HTTP/1.1 503 "));
        halt(addr, "");
        assert!(app.input.is_halted());
        halt(addr, r#"{"off": true}"#);
        app.clients.store(0, SeqCst);

        // Whoever only waits is told at once, and not of the stop of another task.
        let count = |reply: &str| reply.split("\"count\":").nth(1).unwrap()[..1].parse::<u64>().unwrap();
        let before = count(&asked(addr, "GET", "/halt", TOKEN, ""));
        let waits = |task: &str| {
            let path = format!("/halt?task={task}&after={before}&wait_ms=400");
            let headers = format!("{TOKEN}{OF_THE_EYE}");
            thread::spawn(move || (asked(addr, "GET", &path, &headers, ""), Instant::now()))
        };
        let (own, other) = (waits("a"), waits("b"));
        sleep(Duration::from_millis(100));
        let since = Instant::now();
        halt(addr, r#"{"task": "a"}"#);
        let ((own, at), (other, _)) = (own.join().unwrap(), other.join().unwrap());
        assert!(own.contains("\"halted\":true") && at - since < Duration::from_millis(150), "{own}");
        assert!(other.contains("\"halted\":false"), "{other}");
    }

    #[test]
    fn a_client_says_which_of_its_tasks_acts() {
        let _one_at_a_time = apps(&["Mail", "Notes"]);
        let (_, addr) = served("tasks");
        let ask = |id: &str, app: &str| {
            let actions = json!([{"type": "key", "key": "a", "app": app}]);
            let body = json!({"actions": actions, "task": {"id": id, "name": "Write to Kim", "running": ["kim"]}});
            let mut reply = String::new();
            post(addr, "X-Eyeline-Session: one\r\n", &body).read_to_string(&mut reply).unwrap();
            reply
        };
        assert!(ask("kim", "Notes").starts_with("HTTP/1.1 200 "));
        let refused = ask("", "Notes");
        assert!(refused.starts_with("HTTP/1.1 409 ") && refused.contains(r#"the task \"Write to Kim\""#), "{refused}");
        assert!(ask("", "Mail").starts_with("HTTP/1.1 200 "));
        let mut reply = String::new();
        post(addr, "", &json!({"actions": [], "task": 5})).read_to_string(&mut reply).unwrap();
        assert!(reply.starts_with("HTTP/1.1 400 "), "{reply}");
    }

    #[test]
    fn keys_that_name_no_app_go_only_to_the_one_that_the_same_connector_used_last() {
        let _one_at_a_time = desktop(&[("Editor", 0..2020), ("Browser", 0..2020)]);
        let (_, addr) = served("sessions");
        let ask = |session: &str, body: Value| {
            let mut reply = String::new();
            post(addr, session, &body).read_to_string(&mut reply).unwrap();
            reply
        };
        let (one, two, none) = ("X-Eyeline-Session: one\r\n", "X-Eyeline-Session: two\r\n", "");
        let open = |app: &str| json!({"type": "open_app", "app": app});
        let keys = || json!({"type": "key", "key": "a"});
        for (this, other) in [(one, two), (one, none), (none, one)] {
            assert!(ask(this, open("Editor")).starts_with("HTTP/1.1 200 "));
            assert!(ask(other, open("Browser")).starts_with("HTTP/1.1 200 "));
            let refused = ask(this, keys());
            assert!(
                refused.starts_with("HTTP/1.1 409 ") && refused.contains("you have not chosen an app"),
                "{refused}"
            );
            assert!(ask(this, open("Editor")).starts_with("HTTP/1.1 200 "));
            assert!(ask(this, keys()).starts_with("HTTP/1.1 200 "));
            assert_eq!(std::mem::take(&mut lock(&DESKTOP).got), ["Editor got a"]);
        }
    }

    #[test]
    fn only_the_owner_switches_input_on_and_off_and_the_choice_is_kept() {
        let _one_at_a_time = desktop(&[("TextEdit", 0..2020)]);
        let file = crate::settings::tests::temp("allow-input");
        let owner = Store::open(file.clone()).unwrap();
        let (hub, input) = (Hub::new(), Input::start(false, owner.clone()).ok().unwrap());
        let wait = |input: &Input| act(input, &hub, json!({"type": "wait", "ms": 1})).err().map(|e| e.status);
        assert_eq!((wait(&input), input.state()), (Some(403), "disabled"));
        input.allow(true).unwrap();
        assert_eq!((wait(&input), input.state()), (None, "agent"));
        let next_start = Input::start(false, owner.clone()).ok().unwrap();
        assert_eq!(wait(&next_start), None);

        input.allow(false).unwrap();
        assert_eq!((wait(&input), wait(&next_start), input.state()), (Some(403), Some(403), "disabled"));
        // It also ends what --allow-input began.
        let by_option = Input::start(true, owner).ok().unwrap();
        assert_eq!(wait(&by_option), None);
        by_option.allow(false).unwrap();
        assert_eq!(wait(&by_option), Some(403));
        std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
    }

    #[test]
    fn places_are_read_in_the_picture_that_the_client_was_shown() {
        let _one_at_a_time = desktop(&[("TextEdit", 0..2020)]);
        let (hub, input) = (Hub::new(), Input::start(true, owner()).ok().unwrap());
        let cursor = || lock(&DESKTOP).cursor;
        assert_eq!(act(&input, &hub, json!({"type": "move", "x": 5, "y": 5})).err().map(|e| e.status), Some(400));

        published_frame(&hub, 1);
        // A move is for hovering, so the pointer stays.
        act(&input, &hub, json!({"type": "move", "x": 640, "y": 360})).unwrap();
        assert_eq!(cursor(), (1060, 590));
        // A client that was sent a half-size image names its size and still lands on the same spot.
        act(&input, &hub, json!({"type": "move", "x": 320, "y": 180, "w": 640, "h": 360, "seq": 1})).unwrap();
        assert_eq!(cursor(), (1060, 590));
        // A client may only name a frame older than the history keeps; the newest geometry serves it.
        act(&input, &hub, json!({"type": "move", "x": 640, "y": 360, "seq": 9})).unwrap();
        assert_eq!(cursor(), (1060, 590));
        for size in [json!({"w": 0, "h": 360}), json!({"w": 640, "h": 0})] {
            let mut body = json!({"type": "move", "x": 0, "y": 0});
            body.as_object_mut().unwrap().extend(size.as_object().unwrap().clone());
            assert_eq!(act(&input, &hub, body).err().map(|e| e.status), Some(400));
        }
        // Rounding jitter is not the owner's hand.
        lock(&DESKTOP).cursor = (1063, 591);
        act(&input, &hub, json!({"type": "move", "x": 640, "y": 360})).unwrap();
        assert_eq!((input.state(), input.human_epoch()), ("agent", 0));
    }
}

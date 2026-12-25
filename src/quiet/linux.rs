//! The real apps of a Linux desktop, through AT-SPI: which window is meant, what is at a place in it, and what a control
//! does without the mouse and the keyboard. No event can be sent to one app alone, so what a control does not offer
//! itself is left to the real ones.

use super::atspi::{self, Range, Said};
use super::menu::Shortcut;
use super::{Facts, Fault, Kind, Point, Rect, Target, engine};
use crate::apps::{self, App};
use crate::bus::{Bus, Place, all, both, wait};
use crate::hub::lock;
use crate::input::{Button, How, Modifier};
use crate::x11::{self, x};
use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant};
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _};
use zbus::{OwnedObjectPath, OwnedVariant, Variant};

/// How long an app may take for one answer.
const ANSWERS: Duration = Duration::from_secs(1);
/// How long what an app said about a control stands for a question about the same moment.
const STILL_TRUE: Duration = Duration::from_millis(500);
/// How long an answer that came along with another one waits for somebody to ask for it. As long as a window is looked at.
const WAITS: Duration = Duration::from_secs(3);
/// How long a field in the background is the one that is meant.
const MEANS: Duration = Duration::from_secs(120);
/// How long the control with the keyboard is looked for.
const LOOKS_FOR_FOCUS: Duration = Duration::from_secs(1);
/// How long after its start an app is given time to tell of its windows, and how much.
const NEW: Duration = Duration::from_secs(10);
const TELLS: Duration = Duration::from_secs(3);
/// The most that is asked about in one control.
const PARTS: usize = 600;
/// The most choices of a box that are told.
const CHOICES: usize = 60;
/// How far one notch of the wheel moves most apps.
const NOTCH: f64 = 100.0;
/// Apps that draw their own controls and say nothing about them.
const CANVAS: [&str; 7] = ["gimp", "blender", "resolve", "krita", "inkscape", "unityhub", "unrealeditor"];

const ACCESSIBLE: &str = "org.a11y.atspi.Accessible";
const ACTION: &str = "org.a11y.atspi.Action";
const APPLICATION: &str = "org.a11y.atspi.Application";
const COMPONENT: &str = "org.a11y.atspi.Component";
const EDITABLE: &str = "org.a11y.atspi.EditableText";
const SELECTION: &str = "org.a11y.atspi.Selection";
const TEXT: &str = "org.a11y.atspi.Text";
const VALUE: &str = "org.a11y.atspi.Value";
/// The control that a label is for says so with this number.
const LABELLED_BY: u32 = 2;
/// Bring it into view, wherever that is.
const ANYWHERE: u32 = 6;

pub enum Value<'a> {
    Yes(bool),
    Text(&'a str),
    Number(f64),
    Range(usize, usize),
}

/// What was learned on this bus about those who are on it. Another bus gives the same names to others.
#[derive(Default)]
struct Known {
    pids: HashMap<String, u32>,
    toolkits: HashMap<String, String>,
}

static KNOWN: LazyLock<Mutex<Known>> = LazyLock::new(Mutex::default);

/// The bus on which apps tell of their controls, and its address.
static BUS: Mutex<Option<(Arc<Bus>, String)>> = Mutex::new(None);

/// That bus. It can go away with its launcher, and then there is a new one.
fn bus() -> Result<Arc<Bus>, String> {
    let mut known = lock(&BUS);
    match known.as_ref().filter(|(bus, _)| !bus.is_closed()) {
        Some((bus, _)) => Ok(bus.clone()),
        None => join(&mut known),
    }
}

/// Whether new apps tell of themselves on another bus than the one that is known. From then on that one is used.
fn has_moved() -> bool {
    let mut known = lock(&BUS);
    let before = known.as_ref().map(|(_, address)| address.clone());
    join(&mut known).is_ok() && known.as_ref().map(|(_, address)| address.clone()) != before
}

/// Ask where the bus is, and connect with it if that is somewhere else.
fn join(known: &mut Option<(Arc<Bus>, String)>) -> Result<Arc<Bus>, String> {
    let session = Bus::session(ANSWERS)?;
    let broker = Place { of: "org.a11y.Bus".into(), path: "/org/a11y/bus".into() };
    let ask = async {
        // Some libraries tell nothing until somebody has said that it is wanted.
        let _ = session.set(&broker, "org.a11y.Status", "IsEnabled", Variant::Bool(true)).await;
        session.ask::<String>(&broker, "org.a11y.Bus", "GetAddress", &()).await
    };
    let address = wait(ask).map_err(|e| e.to_string())?;
    if let Some((bus, _)) = known.as_ref().filter(|(bus, at)| *at == address && !bus.is_closed()) {
        return Ok(bus.clone());
    }
    let new = Arc::new(Bus::at(&address, ANSWERS)?);
    *lock(&KNOWN) = Known::default();
    *known = Some((new.clone(), address));
    Ok(new)
}

fn fault(e: zbus::Error) -> Fault {
    use zbus::fdo::Error as Of;
    match e {
        // The control, or its whole program.
        zbus::Error::FDO(e) => match *e {
            Of::ServiceUnknown(_) | Of::NameHasNoOwner(_) | Of::UnknownObject(_) | Of::Disconnected(_) => Fault::Gone,
            Of::NoReply(_) | Of::Timeout(_) | Of::TimedOut(_) => Fault::Perhaps,
            other => Fault::No(format!("the app refused ({other})")),
        },
        zbus::Error::InputOutput(e) if e.kind() == std::io::ErrorKind::TimedOut => Fault::Perhaps,
        other => Fault::No(format!("the app refused ({other})")),
    }
}

/// One control of an app, or something that belongs to it.
#[derive(Clone)]
pub enum Node {
    Control(Arc<Control>),
    /// An area with one of its scroll bars, which goes from 0 to 1.
    Bar {
        area: Arc<Control>,
        bar: Arc<Control>,
    },
    /// All that an area holds, of which it shows a part.
    Inside(Arc<Control>),
}

pub struct Control {
    place: Place,
    read: Mutex<Read>,
}

/// What a control said, and when.
struct Read {
    said: Said,
    parent: Option<Place>,
    at: Instant,
    /// Whether somebody has had it. The next one who asks wants to know how it is by then.
    told: bool,
}

impl PartialEq for Node {
    fn eq(&self, other: &Node) -> bool {
        match (self, other) {
            (Node::Control(a), Node::Control(b)) | (Node::Inside(a), Node::Inside(b)) => a.place == b.place,
            (Node::Bar { bar: a, .. }, Node::Bar { bar: b, .. }) => a.place == b.place,
            _ => false,
        }
    }
}

fn place((of, path): (String, OwnedObjectPath)) -> Option<Place> {
    let path = path.as_str().to_string();
    // This path stands for nothing.
    (!path.ends_with("/null")).then_some(Place { of, path })
}

/// Which library drew the controls of an app. It does not change.
async fn toolkit(bus: &Bus, of: &str) -> String {
    if let Some(known) = lock(&KNOWN).toolkits.get(of) {
        return known.clone();
    }
    let root = Place { of: of.into(), path: "/org/a11y/atspi/accessible/root".into() };
    let name = bus.property::<String>(&root, APPLICATION, "ToolkitName").await.unwrap_or_default();
    lock(&KNOWN).toolkits.insert(of.into(), name.clone());
    name
}

/// Ask for everything about a control, as much of it as possible at once.
async fn read(bus: &Bus, place: &Place) -> zbus::Result<(Said, Option<Place>)> {
    let properties = "org.freedesktop.DBus.Properties";
    let about = bus.ask::<HashMap<String, OwnedVariant>>(place, properties, "GetAll", &(ACCESSIBLE,));
    let role = bus.ask::<u32>(place, ACCESSIBLE, "GetRole", &());
    let states = bus.ask::<Vec<u32>>(place, ACCESSIBLE, "GetState", &());
    let offers = bus.ask::<Vec<String>>(place, ACCESSIBLE, "GetInterfaces", &());
    let ((about, role), (states, offers)) = both(both(about, role), both(states, offers)).await;
    let (mut about, states) = (about?, states?);
    let mut text = |name: &str| about.remove(name).and_then(|v| String::try_from(v).ok()).unwrap_or_default();
    let mut said = Said {
        role: role?,
        name: text("Name"),
        help: text("Description"),
        states: states.iter().take(2).enumerate().fold(0, |all, (i, part)| all | u64::from(*part) << (32 * i)),
        offers: offers?.iter().map(|name| name.rsplit('.').next().unwrap_or(name).to_string()).collect(),
        toolkit: toolkit(bus, &place.of).await,
        ..Said::default()
    };
    let parent =
        about.remove("Parent").and_then(|v| <(String, OwnedObjectPath)>::try_from(v).ok()).and_then(self::place);
    let coordinates = u32::from(x11::is_wayland());
    let frame = async {
        if !said.offers("Component") || !said.is_shown() {
            return Rect::default();
        }
        let lies = bus.ask::<((i32, i32, i32, i32),)>(place, COMPONENT, "GetExtents", &(coordinates,)).await;
        lies.map(|((x, y, w, h),)| Rect { x: x.into(), y: y.into(), w: w.into(), h: h.into() }).unwrap_or_default()
    };
    let actions = async {
        if !said.offers("Action") {
            return Vec::new();
        }
        let all = bus.ask::<Vec<(String, String, String)>>(place, ACTION, "GetActions", &()).await;
        all.unwrap_or_default().into_iter().map(|(name, _, keys)| (name, keys)).collect()
    };
    let range = async {
        if !said.offers("Value") {
            return None;
        }
        let one = |name| bus.property::<f64>(place, VALUE, name);
        let ((now, least), (most, step)) =
            both(both(one("CurrentValue"), one("MinimumValue")), both(one("MaximumValue"), one("MinimumIncrement")))
                .await;
        Some(Range { now: now.ok()?, least: least.ok()?, most: most.ok()?, step: step.unwrap_or(0.0) })
    };
    let words = async {
        if !said.has_text() {
            return None;
        }
        bus.ask::<String>(place, TEXT, "GetText", &(0i32, -1i32)).await.ok()
    };
    let label = async {
        if !said.needs_label() {
            return None;
        }
        let all = bus.ask::<Vec<(u32, Vec<(String, OwnedObjectPath)>)>>(place, ACCESSIBLE, "GetRelationSet", &()).await;
        let of =
            all.ok()?.into_iter().find(|(kind, _)| *kind == LABELLED_BY)?.1.into_iter().next().and_then(self::place)?;
        bus.property::<String>(&of, ACCESSIBLE, "Name").await.ok()
    };
    let ((frame, actions), ((range, words), label)) = both(both(frame, actions), both(both(range, words), label)).await;
    (said.frame, said.actions, said.range, said.text) = (frame, actions, range, words);
    said.take_label(label);
    Ok((said, parent))
}

impl Control {
    async fn new(bus: &Bus, place: Place) -> zbus::Result<Arc<Control>> {
        let (said, parent) = read(bus, &place).await?;
        Ok(Arc::new(Control { place, read: Mutex::new(Read { said, parent, at: Instant::now(), told: false }) }))
    }

    /// How it is at this moment.
    fn ask(&self) -> Result<Said, Fault> {
        let bus = bus().map_err(Fault::No)?;
        let (said, parent) = wait(read(&bus, &self.place)).map_err(fault)?;
        *lock(&self.read) = Read { said: said.clone(), parent, at: Instant::now(), told: true };
        Ok(said)
    }

    /// How it is now.
    fn now(&self) -> Result<Said, Fault> {
        let mut read = lock(&self.read);
        if !read.told && read.at.elapsed() < WAITS {
            read.told = true;
            return Ok(read.said.clone());
        }
        drop(read);
        self.ask()
    }

    /// How it was a moment ago, for more questions about what was just seen.
    fn lately(&self) -> Result<Said, Fault> {
        let read = lock(&self.read);
        if read.at.elapsed() < STILL_TRUE {
            return Ok(read.said.clone());
        }
        drop(read);
        self.ask()
    }

    fn call<R>(
        &self,
        interface: &str,
        method: &str,
        with: &(impl serde::Serialize + zbus::DynamicType),
    ) -> Result<R, Fault>
    where
        R: for<'d> serde::Deserialize<'d> + zbus::Type,
    {
        wait(bus().map_err(Fault::No)?.ask(&self.place, interface, method, with)).map_err(fault)
    }

    /// The same for what answers only whether it did it.
    fn does(
        &self,
        interface: &str,
        method: &str,
        with: &(impl serde::Serialize + zbus::DynamicType),
    ) -> Result<(), Fault> {
        if self.call::<bool>(interface, method, with)? {
            Ok(())
        } else {
            Err(Fault::No("the app did not do it".into()))
        }
    }

    fn whole_text(&self) -> Option<String> {
        self.lately().ok().filter(|said| !said.is_secret() && said.offers("Text"))?;
        self.call(TEXT, "GetText", &(0i32, -1i32)).ok()
    }

    /// Where the selected text begins and ends, or the cursor twice, in characters.
    fn marked(&self) -> Option<(i32, i32)> {
        self.lately().ok().filter(|said| !said.is_secret() && said.offers("Text"))?;
        let count: i32 = self.call(TEXT, "GetNSelections", &()).ok()?;
        if count > 0 {
            let (from, to): (i32, i32) = self.call(TEXT, "GetSelection", &(0i32,)).ok()?;
            return Some((from.min(to), from.max(to)));
        }
        let at = wait(bus().ok()?.property::<i32>(&self.place, TEXT, "CaretOffset")).ok()?;
        Some((at, at))
    }

    /// Put text at the cursor, in the place of what is selected.
    fn insert(&self, text: &str) -> Result<(), Fault> {
        let (from, to) = self.marked().ok_or_else(|| Fault::No("it does not say where its cursor is".into()))?;
        if from < to {
            self.does(EDITABLE, "DeleteText", &(from, to))?;
        }
        if text.is_empty() {
            return Ok(());
        }
        // Gtk counts bytes here and Qt characters.
        let in_characters = self.lately()?.toolkit.eq_ignore_ascii_case("qt");
        let length = if in_characters { text.encode_utf16().count() } else { text.len() } as i32;
        self.does(EDITABLE, "InsertText", &(from, text, length))?;
        // Some leave the cursor where it was.
        let _ = self.does(TEXT, "SetCaretOffset", &(from + text.chars().count() as i32,));
        Ok(())
    }
}

/// The field that was chosen last in each app in the background. What is typed there goes to it, and so do the keys once
/// the app is in front. Several agents can work at a time, each in an app of its own.
static MEANT: Mutex<Vec<Meant>> = Mutex::new(Vec::new());

struct Meant {
    pid: u32,
    /// None once it is gone, or once the person has gone on in that app themselves. The agent still believes that it is
    /// chosen, so nothing is typed there until it chooses again.
    node: Option<Node>,
    since: Instant,
    /// When somebody had last pressed something in that app.
    pressed: Option<u32>,
}

enum Choice {
    /// Nobody has chosen a field there, or too long ago.
    Nothing,
    /// The one that was chosen is not valid any more.
    Lost,
    On(Node),
}

fn choice(pid: u32) -> Choice {
    let known = |m: &&Meant| m.pid == pid && m.since.elapsed() < MEANS;
    let found = lock(&MEANT).iter().find(known).map(|m| (m.node.clone(), m.since, m.pressed));
    let Some((node, since, pressed)) = found else { return Choice::Nothing };
    let Some(node) = node else { return Choice::Lost };
    let is_there = match node.control().and_then(|control| control.lately()) {
        Ok(said) => said.is_shown(),
        // One that does not answer now can still be there.
        Err(e) => !matches!(e, Fault::Gone),
    };
    if is_there && !is_later(last_press(pid), pressed) {
        return Choice::On(node);
    }
    lock(&MEANT).iter_mut().filter(|m| m.pid == pid && m.since == since).for_each(|m| m.node = None);
    Choice::Lost
}

fn meant(pid: u32) -> Option<Node> {
    match choice(pid) {
        Choice::On(node) => Some(node),
        Choice::Nothing | Choice::Lost => None,
    }
}

fn forget_in(pid: u32) {
    lock(&MEANT).retain(|m| m.pid != pid && m.since.elapsed() < MEANS);
}

/// When somebody last pressed a button or a key in a window of this app, by the clock of the X server. The apps write that
/// down themselves. That a window came to the front, or that the pointer went over it, does not count.
fn last_press(pid: u32) -> Option<u32> {
    if x11::is_wayland() {
        return None;
    }
    let x = x().ok()?;
    let (time, beside) = (x.atom("_NET_WM_USER_TIME").ok()?, x.atom("_NET_WM_USER_TIME_WINDOW").ok()?);
    let read = |window, what, kind: AtomEnum| {
        let told = x.to.get_property(false, window, what, kind, 0, 1).ok()?.reply().ok()?;
        told.value32()?.next().filter(|number| *number != 0)
    };
    let of_app = x.windows().into_iter().filter(|window| window.pid == pid);
    // Some keep it in a window that is there for nothing else.
    let times = of_app.flat_map(|window| {
        let other = read(window.number, beside, AtomEnum::WINDOW);
        [Some(window.number), other].into_iter().flatten().filter_map(|at| read(at, time, AtomEnum::CARDINAL)).max()
    });
    times.reduce(|a, b| if is_later(Some(a), Some(b)) { a } else { b })
}

/// The clock of an X server starts again after seven weeks.
fn is_later(now: Option<u32>, then: Option<u32>) -> bool {
    match (now, then) {
        (Some(now), Some(then)) => now.wrapping_sub(then) as i32 > 0,
        (now, _) => now.is_some(),
    }
}

fn front_pid() -> Option<u32> {
    apps::keyboard_target().ok().map(|app| app.pid)
}

impl Node {
    fn at(place: Place) -> Option<Node> {
        let bus = bus().ok()?;
        Some(Node::Control(wait(Control::new(&bus, place)).ok()?))
    }

    fn control(&self) -> Result<&Arc<Control>, Fault> {
        match self {
            Node::Control(control) => Ok(control),
            _ => Err(Fault::No("only a control does that".into())),
        }
    }

    pub fn facts(&self) -> Result<Facts, Fault> {
        match self {
            Node::Control(control) => {
                let mut facts = control.now()?.facts();
                let of = lock(&MEANT).iter().find(|m| m.node.as_ref() == Some(self)).map(|m| m.pid);
                facts.focused |= of.is_some_and(|pid| meant(pid).as_ref() == Some(self));
                Ok(facts)
            }
            Node::Bar { bar, .. } => bar.now().map(|said| said.facts()),
            Node::Inside(_) => {
                Ok(Facts { role: "AXGroup".into(), frame: self.frame().unwrap_or_default(), ..Facts::default() })
            }
        }
    }

    pub fn parent(&self) -> Option<Node> {
        match self {
            Node::Control(control) => {
                let above = lock(&control.read).parent.clone()?;
                // The app itself lies above its windows, and above that all of them.
                Node::at(above).filter(|node| !matches!(node, Node::Control(c) if lock(&c.read).said.is_app()))
            }
            Node::Bar { area, .. } | Node::Inside(area) => Some(Node::Control(area.clone())),
        }
    }

    /// What lies right in it. `_role` is for systems that name the children of some controls in a way of their own.
    pub fn children(&self, _role: &str) -> Vec<Node> {
        let Node::Control(control) = self else { return Vec::new() };
        let said = lock(&control.read).said.clone();
        if said.is_leaf() {
            return Vec::new();
        }
        let mut parts = inside(&control.place);
        if said.is_tab_list() {
            // A page hangs on its tab, but it lies beside it, and the tab may not even be shown.
            let chosen = parts.iter().filter(|tab| lock(&tab.read).said.is_chosen_tab());
            let pages: Vec<_> = chosen.flat_map(|tab| inside(&tab.place)).collect();
            parts.extend(pages);
        }
        parts.into_iter().map(Node::Control).collect()
    }

    pub fn element(&self, name: &str) -> Result<Node, i32> {
        let Node::Control(area) = self else { return Err(0) };
        let across = name == "AXHorizontalScrollBar";
        let bar = inside(&area.place).into_iter().find(|part| lock(&part.read).said.is_scroll_bar(across));
        bar.map(|bar| Node::Bar { area: area.clone(), bar }).ok_or(0)
    }

    pub fn elements(&self, name: &str) -> Vec<Node> {
        match self {
            Node::Control(control) if name == "AXContents" => vec![Node::Inside(control.clone())],
            _ => Vec::new(),
        }
    }

    pub fn frame(&self) -> Option<Rect> {
        match self {
            Node::Control(control) => Some(control.lately().ok()?.facts().frame).filter(|frame| !frame.is_empty()),
            Node::Bar { bar, .. } => Some(bar.lately().ok()?.frame),
            Node::Inside(area) => {
                let mut frame = area.lately().ok()?.frame;
                for part in inside(&area.place) {
                    let said = lock(&part.read).said.clone();
                    let hidden = said.range.map_or(0.0, |range| Said::hidden(range, NOTCH));
                    frame.h += if said.is_scroll_bar(false) { hidden } else { 0.0 };
                    frame.w += if said.is_scroll_bar(true) { hidden } else { 0.0 };
                }
                Some(frame)
            }
        }
    }

    pub fn is(&self, name: &str) -> bool {
        self.facts().is_ok_and(|facts| match name {
            "AXFocused" => facts.focused,
            "AXSelected" => facts.selected,
            "AXEnabled" => facts.enabled,
            _ => false,
        })
    }

    pub fn number(&self, name: &str) -> Option<f64> {
        match (self, name) {
            (Node::Bar { bar, .. }, "AXValue") => {
                let range = bar.ask().ok()?.range?;
                Some((range.now - range.least) / (range.most - range.least).max(f64::EPSILON))
            }
            (Node::Control(control), "AXNumberOfCharacters") => {
                Some(control.whole_text()?.encode_utf16().count() as f64)
            }
            (Node::Control(control), name) => {
                let range = control.now().ok()?.range?;
                match name {
                    "AXValue" => Some(range.now),
                    "AXMinValue" => Some(range.least),
                    "AXMaxValue" => Some(range.most),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    pub fn text(&self, name: &str) -> Option<String> {
        let control = self.control().ok()?;
        let whole = control.whole_text()?;
        match name {
            "AXValue" => Some(whole),
            "AXSelectedText" => {
                let (from, to) = control.marked()?;
                Some(whole.chars().skip(from.max(0) as usize).take((to - from).max(0) as usize).collect())
            }
            _ => None,
        }
    }

    /// The selected text, in units of UTF-16.
    pub fn range(&self, name: &str) -> Option<(usize, usize)> {
        let control = self.control().ok().filter(|_| name == "AXSelectedTextRange")?;
        let (whole, (from, to)) = (control.whole_text()?, control.marked()?);
        let from = atspi::units(&whole, from.max(0) as usize);
        Some((from, atspi::units(&whole, to.max(0) as usize) - from))
    }

    pub fn can(&self, action: &str) -> bool {
        let Node::Control(control) = self else { return false };
        action == "AXScrollToVisible" || control.lately().is_ok_and(|said| said.way(action).is_some())
    }

    pub fn settable(&self, name: &str) -> bool {
        match self {
            Node::Control(control) => control.lately().is_ok_and(|said| said.settable(name)),
            Node::Bar { .. } => name == "AXValue",
            Node::Inside(_) => false,
        }
    }

    pub fn set(&self, name: &str, value: Value) -> Result<(), Fault> {
        if let (Node::Bar { bar, .. }, Value::Number(to)) = (self, &value) {
            let range = bar.ask()?.range.ok_or(Fault::Gone)?;
            return set_number(bar, range.least + to.clamp(0.0, 1.0) * (range.most - range.least));
        }
        let control = self.control()?;
        // Asked anew, so that nothing is written into a field that has become one for a password.
        let said = control.ask()?;
        if said.is_secret() && name != "AXFocused" {
            return Err(Fault::No(super::SECRET.into()));
        }
        match (name, value) {
            ("AXFocused", Value::Yes(true)) => self.focus(&said),
            ("AXSelected", Value::Yes(true)) => {
                let above = lock(&control.read).parent.clone().ok_or(Fault::Gone)?;
                let at: i32 = control.call(ACCESSIBLE, "GetIndexInParent", &())?;
                let bus = bus().map_err(Fault::No)?;
                match wait(bus.ask::<bool>(&above, SELECTION, "SelectChild", &(at,))).map_err(fault)? {
                    true => Ok(()),
                    false => Err(Fault::No("the list did not choose it".into())),
                }
            }
            ("AXSelectedText", Value::Text(text)) => control.insert(text),
            ("AXSelectedTextRange", Value::Range(from, length)) => {
                let whole = control.whole_text().ok_or(Fault::Gone)?;
                let of = |units| atspi::characters(&whole, units) as i32;
                let (from, to) = (of(from), of(from + length));
                let has: i32 = control.call(TEXT, "GetNSelections", &())?;
                match has > 0 {
                    true => control.does(TEXT, "SetSelection", &(0i32, from, to)),
                    false => control.does(TEXT, "AddSelection", &(from, to)),
                }
            }
            ("AXValue", Value::Text(text)) => control.does(EDITABLE, "SetTextContents", &(text,)),
            ("AXValue", Value::Number(to)) => set_number(control, to),
            _ => Err(Fault::No(format!("nobody can set {name} here"))),
        }
    }

    /// In front, a field gets the keyboard. In the background that would bring its window forward, so the field is
    /// remembered.
    fn focus(&self, said: &Said) -> Result<(), Fault> {
        let control = self.control()?;
        let pid = pid_of(&control.place.of).ok_or(Fault::Gone)?;
        if front_pid() == Some(pid) {
            forget_in(pid);
            return control.does(COMPONENT, "GrabFocus", &());
        }
        if !said.settable("AXFocused") {
            return Err(Fault::No("only an app in front gives its keyboard to a field like this".into()));
        }
        forget_in(pid);
        lock(&MEANT).push(Meant { pid, node: Some(self.clone()), since: Instant::now(), pressed: last_press(pid) });
        Ok(())
    }

    pub fn perform(&self, action: &str) -> Result<(), Fault> {
        let control = self.control()?;
        if action == "AXScrollToVisible" {
            return control.does(COMPONENT, "ScrollTo", &(ANYWHERE,));
        }
        // Asked anew: what an action is called can depend on how the control is now.
        let way = control.ask()?.way(action).ok_or_else(|| Fault::No("it does nothing of the kind".into()))?;
        control.does(ACTION, "DoAction", &(way as i32,))
    }

    pub fn hash(&self) -> usize {
        let place = match self {
            Node::Control(control) | Node::Inside(control) => &control.place,
            Node::Bar { bar, .. } => &bar.place,
        };
        let letters = place.of.bytes().chain(place.path.bytes());
        letters.fold(17usize, |all, b| all.wrapping_mul(31).wrapping_add(b.into()))
    }

    /// The keys of a menu item, if it has any and works in the background.
    pub fn shortcut(&self) -> Option<Shortcut> {
        let said = self.control().ok()?.lately().ok()?;
        let keys = said.actions.iter().find_map(|(_, keys)| atspi::shortcut(keys))?;
        (!super::needs_keyboard(&keys)).then_some(keys)
    }
}

fn set_number(control: &Control, to: f64) -> Result<(), Fault> {
    let bus = bus().map_err(Fault::No)?;
    wait(bus.set(&control.place, VALUE, "CurrentValue", Variant::F64(to))).map_err(fault)
}

/// Everything right in a control, with all that it says about itself.
fn inside(place: &Place) -> Vec<Arc<Control>> {
    parts_of(place).all
}

/// The parts of a control, and whether every one of them was told.
struct Parts {
    all: Vec<Arc<Control>>,
    is_whole: bool,
}

fn parts_of(place: &Place) -> Parts {
    let nothing = Parts { all: Vec::new(), is_whole: false };
    let Ok(bus) = bus() else { return nothing };
    wait(async {
        let told = bus.ask::<Vec<(String, OwnedObjectPath)>>(place, ACCESSIBLE, "GetChildren", &()).await;
        let Ok(told) = told else { return nothing };
        let places: Vec<_> = told.into_iter().filter_map(self::place).collect();
        let count = places.len();
        let parts = places.into_iter().take(PARTS).map(|part| Control::new(&bus, part));
        let parts: Vec<_> = all(parts).await.into_iter().flatten().collect();
        Parts { is_whole: parts.len() == count, all: parts }
    })
}

/// The program that has this name on the bus. No other one gets it later.
fn pid_of(name: &str) -> Option<u32> {
    if let Some(pid) = lock(&KNOWN).pids.get(name) {
        return Some(*pid);
    }
    let broker = Place { of: "org.freedesktop.DBus".into(), path: "/org/freedesktop/DBus".into() };
    let pid = wait(bus().ok()?.ask::<u32>(&broker, &broker.of, "GetConnectionUnixProcessID", &(name,))).ok()?;
    lock(&KNOWN).pids.insert(name.into(), pid);
    Some(pid)
}

/// Every app that tells of its controls, by its process.
fn told() -> Vec<(u32, Place)> {
    let registry = Place { of: "org.a11y.atspi.Registry".into(), path: "/org/a11y/atspi/accessible/root".into() };
    let Ok(bus) = bus() else { return Vec::new() };
    let all = wait(bus.ask::<Vec<(String, OwnedObjectPath)>>(&registry, ACCESSIBLE, "GetChildren", &()));
    let all = all.unwrap_or_default().into_iter().filter_map(place);
    all.filter_map(|app| Some((pid_of(&app.of)?, app))).collect()
}

/// The parts of one app on the bus. The registry forgets an app that was stuck for a while, and never takes it back, but
/// the app is still there and answers.
fn told_by(pid: u32) -> Vec<Place> {
    let of_app: Vec<_> = told().into_iter().filter(|(owner, _)| *owner == pid).map(|(_, app)| app).collect();
    let Some(bus) = bus().ok().filter(|_| of_app.is_empty()) else { return of_app };
    let broker = Place { of: "org.freedesktop.DBus".into(), path: "/org/freedesktop/DBus".into() };
    let names = wait(bus.ask::<Vec<String>>(&broker, &broker.of, "ListNames", &())).unwrap_or_default();
    let own = names.into_iter().filter(|name| name.starts_with(':') && pid_of(name) == Some(pid));
    own.map(|name| Place { of: name, path: "/org/a11y/atspi/accessible/root".into() }).collect()
}

/// The windows of an app, as it tells of them now.
fn windows_now(pid: u32) -> Vec<Arc<Control>> {
    let windows = told_by(pid).into_iter().flat_map(|app| inside(&app));
    windows.filter(|window| lock(&window.read).said.is_window()).collect()
}

/// The same for one that may have just started, and shows its window before it tells of it.
fn windows_of(pid: u32) -> Vec<Arc<Control>> {
    let (began, mut asked) = (Instant::now(), false);
    loop {
        let windows = windows_now(pid);
        if !windows.is_empty() {
            return windows;
        }
        if !std::mem::replace(&mut asked, true) && has_moved() {
            continue;
        }
        if began.elapsed() >= TELLS || apps::age(pid).is_none_or(|age| age >= NEW) {
            return windows;
        }
        sleep(Duration::from_millis(50));
    }
}

/// The app in front and every other one, for a session in which nobody else tells of windows.
pub fn apps_told() -> Vec<(u32, String, bool)> {
    let bus = bus();
    let name = |app: &Place| wait(bus.as_ref().ok()?.property::<String>(app, ACCESSIBLE, "Name")).ok();
    let all = told().into_iter().filter_map(|(pid, app)| {
        let windows = inside(&app);
        let is_active = windows.iter().any(|window| lock(&window.read).said.is_active());
        (!windows.is_empty()).then_some((pid, name(&app)?, is_active))
    });
    let mut all: Vec<_> = all.collect();
    all.sort_by_key(|(_, _, is_active)| !is_active);
    all
}

/// Whether an event can be sent to one app alone, wherever the keyboard and the pointer are.
pub fn posts() -> bool {
    false
}

/// The key that goes with letters for commands such as Copy.
pub fn command() -> Modifier {
    Modifier::Ctrl
}

/// The app that shows folders.
pub fn files() -> &'static str {
    "Files"
}

/// How many menus of an app come before its own.
pub fn system_menus() -> usize {
    0
}

/// Whether a control with this role can have a scroll bar.
pub fn may_scroll(role: &str) -> bool {
    role == "AXScrollArea"
}

/// How far one step of a scroll goes in this area.
pub fn step(_area: Rect) -> f64 {
    NOTCH
}

/// The field that was meant while this app was in the background gets the keyboard, now that the app is in front. False
/// if it does not take it, or if it is not valid any more.
pub fn settle(pid: u32) -> bool {
    let node = match choice(pid) {
        Choice::On(node) => node,
        Choice::Nothing => return true,
        Choice::Lost => return false,
    };
    forget_in(pid);
    let Ok(control) = node.control() else { return true };
    if control.does(COMPONENT, "GrabFocus", &()).is_err() {
        return false;
    }
    let began = Instant::now();
    while began.elapsed() < Duration::from_millis(300) {
        if control.ask().is_ok_and(|said| said.facts().focused) {
            return true;
        }
        sleep(Duration::from_millis(10));
    }
    false
}

/// The real mouse presses where the pointer is. In that app the keys go there from now on.
pub fn forget() {
    let there = pointer().and_then(|(x, y)| apps::at(x, y).ok()).map(|hit| hit.app.pid);
    match there {
        Some(pid) => forget_in(pid),
        None => lock(&MEANT).clear(),
    }
}

/// Whether this is a box that is open, with its list inside.
pub fn is_open_box(node: &Node) -> bool {
    node.control().is_ok_and(|control| control.lately().is_ok_and(|said| said.is_open() == Some(true)))
}

/// The items of the menu that a box opens, also while it is closed.
fn items(node: &Node) -> Vec<(String, Node)> {
    let is_box = node.control().is_ok_and(|control| control.lately().is_ok_and(|said| said.is_box()));
    let menus = if is_box { node.children("") } else { Vec::new() };
    let items = menus.iter().flat_map(|menu| menu.children(""));
    items.filter_map(|item| Some((item.facts().ok()?.label, item))).filter(|(label, _)| !label.is_empty()).collect()
}

/// What one can choose in a box, without opening it.
pub fn choices(node: &Node) -> Vec<String> {
    items(node).into_iter().take(CHOICES).map(|(label, _)| label).collect()
}

/// Choose one of them, by its place.
pub fn choose(node: &Node, which: usize) -> Result<(), Fault> {
    items(node).get(which).ok_or(Fault::Gone)?.1.perform("AXPress")
}

/// Linux keeps no app to itself.
pub fn may_use(_app: &App) -> Result<(), String> {
    Ok(())
}

pub fn may_look() -> Result<(), String> {
    bus().map(|_| ()).map_err(|e| format!("this desktop does not tell what its apps show ({e})"))
}

/// The window that an app works in, or would work in if it were in front.
fn main_window(pid: u32) -> Option<x11::Window> {
    let x = x().ok()?;
    let of_app: Vec<_> = x.windows().into_iter().filter(|w| w.pid == pid && !w.is_shell).collect();
    let front = x.active();
    let found = of_app.iter().find(|w| Some(w.number) == front).or_else(|| of_app.iter().find(|w| !w.is_hidden));
    found.or(of_app.first()).cloned()
}

/// The window of `app` that lies uppermost at a place, or without a place the one it works in.
pub fn target(app: &App, at: Option<Point>, kind: Kind) -> Result<Target, String> {
    let of = |window: i64, frame| Target { app: app.clone(), window, frame, kind };
    if x11::is_wayland() {
        if at.is_some() {
            // A picture shows the whole screen, and nobody tells where on it a window lies.
            return Err(x11::WAYLAND.into());
        }
        // An app counts from the corner of its window, and that has no number that others know.
        let windows = windows_of(app.pid);
        let active = |window: &&Arc<Control>| lock(&window.read).said.is_active();
        let Some(window) = windows.iter().find(active).or(windows.first()) else { return Ok(of(0, Rect::default())) };
        let frame = Rect { x: 0.0, y: 0.0, ..lock(&window.read).said.frame };
        return Ok(of(Node::Control(window.clone()).hash() as i64, frame));
    }
    if let Some(at) = at {
        let there = x()?.windows().into_iter().find(|w| w.pid == app.pid && !w.is_hidden && w.frame.has(at));
        let there = there.ok_or_else(|| format!("{} has no window at that point", app.name))?;
        return Ok(of(there.number.into(), there.frame));
    }
    Ok(main_window(app.pid).map_or(of(0, Rect::default()), |w| of(w.number.into(), w.frame)))
}

/// The window that a listed control lies in, where it is now.
pub fn target_of(_node: &Node, listed: &Target) -> Option<Target> {
    Some(Target { frame: window_frame(listed.window)?, ..listed.clone() })
}

pub fn key_window(pid: u32) -> Option<Rect> {
    if x11::is_wayland() { None } else { main_window(pid).map(|window| window.frame) }
}

pub fn window_of(target: &Target) -> Option<Node> {
    let windows = windows_of(target.app.pid);
    if x11::is_wayland() {
        let same = |window: &Arc<Control>| Node::Control(window.clone()).hash() as i64 == target.window;
        return windows.into_iter().find(same).map(Node::Control);
    }
    // The app does not know the number of its window, so it is known by its title and its place.
    let title = x().ok()?.title(target.window as u32).unwrap_or_default();
    let far = |window: &Arc<Control>| {
        let said = lock(&window.read).said.clone();
        let (a, b) = (said.frame, target.frame);
        let off = (a.x - b.x).abs() + (a.y - b.y).abs() + (a.w - b.w).abs() + (a.h - b.h).abs();
        (said.name.trim() != title.trim(), off)
    };
    let best = windows.into_iter().min_by(|a, b| {
        let (a, b) = (far(a), far(b));
        a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
    });
    best.map(Node::Control)
}

/// How a window was put away, if it was.
pub fn put_away(target: &Target) -> Option<&'static str> {
    let windows = x().ok()?.windows();
    windows.iter().any(|w| i64::from(w.number) == target.window && w.is_hidden).then_some("minimised")
}

pub fn window_frame(number: i64) -> Option<Rect> {
    if x11::is_wayland() { Some(Rect { x: 0.0, y: 0.0, w: 1e5, h: 1e5 }) } else { x().ok()?.frame(number as u32) }
}

/// Where the owner's pointer is.
pub fn pointer() -> Option<Point> {
    if x11::is_wayland() {
        return None;
    }
    x().ok()?.pointer().map(|(x, y)| (x.into(), y.into()))
}

/// The control at a place in this very window, whatever covers it.
pub fn hit(target: &Target, at: Point) -> Option<Node> {
    let mut here = window_of(target)?;
    let coordinates = u32::from(x11::is_wayland());
    for _ in 0..40 {
        let control = here.control().ok()?;
        let point = (at.0.round() as i32, at.1.round() as i32, coordinates);
        let found: Result<(String, OwnedObjectPath), _> = control.call(COMPONENT, "GetAccessibleAtPoint", &point);
        let next = found.ok().and_then(place).filter(|place| *place != control.place).and_then(Node::at);
        let Some(next) = next.or_else(|| smallest(&here, at)) else { break };
        here = next;
    }
    Some(here)
}

/// The smallest part of a control that lies at a place, for one that does not find it itself.
fn smallest(node: &Node, at: Point) -> Option<Node> {
    let there = node.children("").into_iter().filter_map(|part| Some((part.frame().filter(|f| f.has(at))?, part)));
    there.min_by(|(a, _), (b, _)| (a.w * a.h).total_cmp(&(b.w * b.h))).map(|(_, part)| part)
}

/// Browsers begin to tell what their pages hold once somebody has asked on the bus, which `bus` has done.
pub fn switch_tree(_pid: u32, _kind: Kind, on: bool) -> bool {
    on && bus().is_ok()
}

pub fn has_page(target: &Target) -> bool {
    let mut open = VecDeque::from_iter(window_of(target));
    for _ in 0..300 {
        let Some(node) = open.pop_front() else { return false };
        let parts = node.children("");
        if node.facts().is_ok_and(|facts| facts.role == "AXWebArea") && !parts.is_empty() {
            return true;
        }
        open.extend(parts);
    }
    false
}

/// What has the keyboard of the app in front.
enum Focus {
    On(Node),
    /// The app has told of everything that it shows, and nothing there has it.
    Nowhere,
    /// The app tells nothing, or not in time.
    Unknown,
}

/// Look for it in these windows of the app.
fn focus_of(pid: u32, windows: impl FnOnce(u32) -> Vec<Arc<Control>>) -> Focus {
    // Mostly it is still the one of the last time.
    static LAST: Mutex<Option<(u32, Arc<Control>)>> = Mutex::new(None);
    let last = lock(&LAST).as_ref().filter(|(of, _)| *of == pid).map(|(_, control)| control.clone());
    if let Some(last) = last.filter(|last| last.ask().is_ok_and(|said| said.facts().focused)) {
        return Focus::On(Node::Control(last));
    }
    let began = Instant::now();
    let mut open = VecDeque::from(windows(pid));
    if open.iter().any(|window| lock(&window.read).said.is_active()) {
        open.retain(|window| lock(&window.read).said.is_active());
    }
    let mut is_whole = !open.is_empty();
    while let Some(control) = open.pop_front() {
        if began.elapsed() >= LOOKS_FOR_FOCUS {
            return Focus::Unknown;
        }
        let parts = parts_of(&control.place);
        is_whole &= parts.is_whole;
        for part in parts.all {
            let said = lock(&part.read).said.clone();
            if said.facts().focused {
                *lock(&LAST) = Some((pid, part.clone()));
                return Focus::On(Node::Control(part));
            }
            if (said.is_shown() || said.is_chosen_tab()) && !said.is_leaf() {
                open.push_back(part);
            }
        }
    }
    if is_whole { Focus::Nowhere } else { Focus::Unknown }
}

/// What has the keyboard of an app. In the background that is the field that was meant last.
pub fn focused(pid: u32) -> Option<Node> {
    if front_pid() != Some(pid) {
        let node = meant(pid)?;
        // As long as somebody goes on there, it stays the one that is meant.
        lock(&MEANT).iter_mut().filter(|m| m.pid == pid).for_each(|m| m.since = Instant::now());
        return Some(node);
    }
    if x11::is_wayland() {
        // Only the person brings an app to the front there, and nobody tells whether they press anything.
        lock(&MEANT).iter_mut().filter(|m| m.pid == pid).for_each(|m| m.node = None);
    }
    match focus_of(pid, windows_of) {
        Focus::On(node) => Some(node),
        Focus::Nowhere | Focus::Unknown => None,
    }
}

fn is_secret(node: &Node) -> Result<bool, Fault> {
    Ok(node.control()?.lately()?.is_secret())
}

/// Whether a password field has the keyboard. What is written into another control does not go there, so an app that
/// does not say keeps nobody from that.
pub fn is_secret_focused() -> bool {
    let focus = front_pid().map(|pid| focus_of(pid, windows_now));
    matches!(focus, Some(Focus::On(node)) if is_secret(&node).unwrap_or(false))
}

/// Whether real keys could reach a password field. If nobody can tell, they could: those that are sent to an app that
/// does not answer wait there, and arrive in whatever has the keyboard.
pub fn may_be_secret() -> bool {
    match front_pid().map_or(Focus::Unknown, |pid| focus_of(pid, windows_of)) {
        Focus::On(node) => is_secret(&node).unwrap_or(true),
        Focus::Nowhere => false,
        Focus::Unknown => true,
    }
}

/// A menu that this app has open, for one that hangs on nothing in its window.
pub fn open_menu(pid: u32) -> Option<Node> {
    let mut open: VecDeque<_> = told_by(pid).into_iter().flat_map(|app| inside(&app)).collect();
    open.retain(|window| lock(&window.read).said.is_popup());
    for _ in 0..30 {
        let control = open.pop_front()?;
        if lock(&control.read).said.is_open_menu() {
            return Some(Node::Control(control));
        }
        open.extend(inside(&control.place));
    }
    None
}

/// The menus of the window that an app works in.
pub fn menu_bar(pid: u32) -> Option<Node> {
    let mut open: VecDeque<_> = windows_of(pid).into();
    for _ in 0..80 {
        let control = open.pop_front()?;
        let said = lock(&control.read).said.clone();
        if said.is_menu_bar() {
            return Some(Node::Control(control));
        }
        if !said.is_leaf() {
            open.extend(inside(&control.place));
        }
    }
    None
}

pub fn kind(app: &App) -> Kind {
    let program = apps::executable(app.pid);
    let name = program.as_deref().and_then(Path::file_stem).map(|name| name.to_string_lossy().to_lowercase());
    // A version can be part of the name.
    if name.is_some_and(|name| CANVAS.iter().any(|known| name.starts_with(known))) {
        return Kind::Canvas;
    }
    program.map_or(Kind::Native, |program| engine::of(&program))
}

const ONLY_IN_FRONT: &str = "Linux sends this only to the app in front";

pub fn click(_: &Target, _: Point, _: Button, _nth: u32, _: &[Modifier]) -> Result<(), String> {
    Err(ONLY_IN_FRONT.into())
}

pub fn wheel(_: &Target, _: Point, _dx: i32, _dy: i32) -> Result<(), String> {
    Err(ONLY_IN_FRONT.into())
}

pub fn has_key(_: char) -> bool {
    false
}

pub fn character(_pid: u32, _: char) -> Result<(), String> {
    Err(ONLY_IN_FRONT.into())
}

pub fn key(_pid: u32, _name: &str, _: &[Modifier]) -> Result<(), String> {
    Err(ONLY_IN_FRONT.into())
}

/// Put text where the owner's next paste takes it from.
pub fn copy(text: &str) {
    if let Err(e) = x11::clipboard::put(text) {
        crate::trace(|| format!("nothing was copied ({e})"));
    }
}

/// Open a folder or a document. Without `front`, the owner's app is brought back by whoever asked, if it lost its place.
pub fn open(path: &Path, app: Option<&str>, front: bool, go_on: &dyn Fn() -> bool) -> Result<(App, How), String> {
    let path = apps::openable(path)?;
    if !go_on() {
        return Err("nobody waits for it any more".into());
    }
    let app = apps::open(&path, app, front)?;
    if front && go_on() {
        apps::raise(&app, None, go_on)?;
    }
    Ok((app, How::Done))
}

/// Open a page of the web in a new tab of this app, or of the default browser.
pub fn open_url(url: &str, app: Option<&str>, front: bool, go_on: &dyn Fn() -> bool) -> Result<(App, How), String> {
    if !go_on() {
        return Err("nobody waits for it any more".into());
    }
    let app = apps::open_url(url, app, front)?;
    if front && go_on() {
        apps::raise(&app, None, go_on)?;
    }
    Ok((app, How::Done))
}

//! The windows and controls of the fake desktop. An app that a test gives none says nothing about itself.

use super::menu::Shortcut;
use super::{Facts, Fault, Kind, Point, Rect, Target};
use crate::apps::App;
use crate::hub::{Frame, ScreenGeom, lock};
use crate::input::driver::{Board, DESKTOP, Desktop};
use crate::input::{Button, How, Modifier, SCROLL_STEP};
use std::path::Path;
use std::sync::Arc;

/// One window or control. Its number is its place in the list, and `inside` is that of what holds it.
#[derive(Clone, Default)]
pub struct Part {
    pub pid: u32,
    pub inside: usize,
    pub facts: Facts,
    /// Actions that it offers and attributes that can be set.
    pub can: &'static [&'static str],
    pub sets: &'static [&'static str],
    /// The app gives this answer once, after it has done what was asked.
    pub answers: Option<Fault>,
    pub gone: bool,
    pub shortcut: Option<Shortcut>,
    pub kind: Option<Kind>,
    /// All of its text is selected.
    pub marked: bool,
    /// Using it brings its app forward.
    pub pushy: bool,
    pub minimised: bool,
    /// A box that opens is open.
    pub is_open: bool,
    /// What one can choose in it.
    pub choices: &'static [&'static str],
    /// The same for a box on a page that does not tell it. It goes to the one that begins with the letters typed so far.
    pub offers: &'static [&'static str],
    pub letters: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Node(pub usize);

pub enum Value<'a> {
    Yes(bool),
    Text(&'a str),
    Number(f64),
    Range(usize, usize),
}

fn with<T>(f: impl FnOnce(&mut Desktop) -> T) -> T {
    f(&mut lock(&DESKTOP))
}

fn app_of(now: &Desktop, pid: u32) -> Option<App> {
    now.apps.iter().find(|(app, _)| app.pid == pid).map(|(app, _)| app.clone())
}

impl Node {
    fn part(&self) -> Part {
        with(|now| now.parts[self.0].clone())
    }

    pub fn hash(&self) -> usize {
        self.0
    }

    pub fn facts(&self) -> Result<Facts, Fault> {
        let slow = with(|now| {
            now.asked += 1;
            now.slow
        });
        std::thread::sleep(slow);
        let part = self.part();
        if part.gone { Err(Fault::Gone) } else { Ok(part.facts) }
    }

    pub fn parent(&self) -> Option<Node> {
        Some(self.part().inside).filter(|i| *i != 0).map(Node)
    }

    pub fn children(&self, _role: &str) -> Vec<Node> {
        with(|now| (1..now.parts.len()).filter(|i| now.parts[*i].inside == self.0).map(Node).collect())
    }

    pub fn can(&self, action: &str) -> bool {
        self.part().can.contains(&action)
    }

    pub fn settable(&self, name: &str) -> bool {
        self.part().sets.contains(&name)
    }

    /// What the app does with it, and then says.
    fn receive(&self, what: &str, change: impl FnOnce(&mut Part)) -> Result<(), Fault> {
        with(|now| {
            let part = &mut now.parts[self.0];
            if part.gone {
                return Err(Fault::Gone);
            }
            change(part);
            let (answer, pushy) = (part.answers.take(), part.pushy);
            let (app, label) = (app_of(now, now.parts[self.0].pid), now.parts[self.0].facts.label.clone());
            if let (true, Some(app)) = (pushy, &app) {
                now.keyboard = Some(app.pid);
            }
            now.deliver(app, &format!("{what} {label:?}"));
            answer.map_or(Ok(()), Err)
        })
    }

    pub fn perform(&self, action: &str) -> Result<(), Fault> {
        self.receive(action, |part| {
            if part.facts.role == "AXCheckBox" {
                part.facts.value = Some(if part.facts.value.as_deref() == Some("1") { "0" } else { "1" }.into());
            }
            if part.facts.subrole == "AXTabButton" {
                part.facts.selected = true;
            }
        })
    }

    pub fn set(&self, name: &str, value: Value) -> Result<(), Fault> {
        if !self.settable(name) {
            return Err(Fault::No("it cannot be set".into()));
        }
        let shown = match &value {
            Value::Yes(on) => on.to_string(),
            Value::Text(text) => format!("{text:?}"),
            Value::Number(n) => n.to_string(),
            Value::Range(at, length) => format!("{at}+{length}"),
        };
        if name == "AXFocused" {
            with(|now| {
                let pid = now.parts[self.0].pid;
                now.parts.iter_mut().filter(|part| part.pid == pid).for_each(|part| part.facts.focused = false);
            });
        }
        self.receive(&format!("{name}={shown} in"), |part| match (name, value) {
            ("AXFocused", _) => part.facts.focused = true,
            ("AXSelected", _) => part.facts.selected = true,
            ("AXSelectedText", Value::Text(text)) => {
                let kept = if part.marked { String::new() } else { part.facts.value.clone().unwrap_or_default() };
                part.facts.value = Some(kept + text);
                part.marked = false;
            }
            (_, Value::Range(_, length)) => part.marked = length > 0,
            (_, Value::Text(text)) => part.facts.value = Some(text.into()),
            (_, Value::Number(n)) => part.facts.value = Some(n.to_string()),
            _ => {}
        })
    }

    pub fn is(&self, name: &str) -> bool {
        let part = self.part();
        match name {
            "AXFocused" => part.facts.focused,
            "AXSelected" => part.facts.selected,
            _ => part.facts.enabled,
        }
    }

    pub fn number(&self, name: &str) -> Option<f64> {
        let value = self.part().facts.value;
        match name {
            "AXMinValue" => Some(0.0),
            "AXMaxValue" => Some(100.0),
            "AXNumberOfCharacters" => Some(value.unwrap_or_default().chars().count() as f64),
            _ => value?.parse().ok(),
        }
    }

    pub fn text(&self, _name: &str) -> Option<String> {
        self.part().facts.value
    }

    pub fn range(&self, _name: &str) -> Option<(usize, usize)> {
        let part = self.part();
        part.marked.then(|| (0, part.facts.value.unwrap_or_default().chars().count()))
    }

    pub fn frame(&self) -> Option<Rect> {
        Some(self.part().facts.frame)
    }

    /// The scroll bar of an area, and what lies in it.
    pub fn element(&self, name: &str) -> Result<Node, i32> {
        let lies = |r: Rect| (r.w > r.h) == (name == "AXHorizontalScrollBar");
        let bar = |part: Part| part.facts.role == "AXScrollBar" && lies(part.facts.frame);
        self.children("").into_iter().find(|node| bar(node.part())).ok_or(-25212)
    }

    pub fn elements(&self, _name: &str) -> Vec<Node> {
        self.children("").into_iter().filter(|node| node.part().facts.role != "AXScrollBar").collect()
    }

    pub fn shortcut(&self) -> Option<Shortcut> {
        self.part().shortcut
    }
}

fn find(test: impl Fn(&Part) -> bool) -> Option<Node> {
    with(|now| (1..now.parts.len()).find(|i| test(&now.parts[*i])).map(Node))
}

pub fn kind(app: &App) -> Kind {
    with(|now| now.parts.iter().filter(|part| part.pid == app.pid).find_map(|part| part.kind)).unwrap_or(Kind::Native)
}

fn window(pid: u32, at: Option<Point>) -> Option<Node> {
    find(|part| part.pid == pid && part.facts.role == "AXWindow" && at.is_none_or(|at| part.facts.frame.has(at)))
}

pub fn target(app: &App, at: Option<Point>, kind: Kind) -> Result<Target, String> {
    let window = window(app.pid, at).ok_or("this app says nothing about its windows")?;
    Ok(Target { app: app.clone(), window: window.0 as i64, frame: window.frame().unwrap_or_default(), kind })
}

/// As on Windows, if a test says so: no event reaches an app that is not in front.
pub fn posts() -> bool {
    with(|now| !now.like_windows)
}

pub fn command() -> Modifier {
    if posts() { Modifier::Meta } else { Modifier::Ctrl }
}

pub fn files() -> &'static str {
    "Finder"
}

pub fn system_menus() -> usize {
    usize::from(posts())
}

pub fn may_scroll(role: &str) -> bool {
    role == "AXScrollArea" || !posts() && matches!(role, "AXList" | "AXWebArea")
}

pub fn step(_area: Rect) -> f64 {
    f64::from(SCROLL_STEP)
}

/// The field that has the keyboard of this app takes real keys from now on.
pub fn settle(pid: u32) -> bool {
    let field = focused(pid).filter(|_| !posts());
    with(|now| {
        if let Some(field) = field {
            let label = now.parts[field.0].facts.label.clone();
            now.got.push(format!("{label:?} has the keyboard"));
        }
    });
    true
}

pub fn forget() {
    with(|now| {
        let quiet = now.like_windows;
        now.parts.iter_mut().filter(|_| quiet).for_each(|part| part.facts.focused = false);
    });
}

pub fn choices(node: &Node) -> Vec<String> {
    node.part().choices.iter().map(|choice| choice.to_string()).collect()
}

pub fn choose(node: &Node, which: usize) -> Result<(), Fault> {
    node.receive(&format!("choice {which} in"), |part| part.facts.value = Some(part.choices[which].into()))
}

pub fn is_open_box(node: &Node) -> bool {
    !posts() && node.part().is_open
}

pub fn may_use(app: &App) -> Result<(), String> {
    let refuses = with(|now| now.as_administrator == Some(app.pid));
    if refuses { Err(format!("{} runs as administrator", app.name)) } else { Ok(()) }
}

pub fn may_look() -> Result<(), String> {
    Ok(())
}

pub fn target_of(_node: &Node, listed: &Target) -> Option<Target> {
    target(&listed.app, None, listed.kind).ok()
}

pub fn window_of(target: &Target) -> Option<Node> {
    Some(Node(target.window as usize))
}

pub fn put_away(target: &Target) -> Option<&'static str> {
    with(|now| now.parts.get(target.window as usize)?.minimised.then_some("minimised"))
}

pub fn window_frame(number: i64) -> Option<Rect> {
    with(|now| Some(now.parts.get(number as usize)?.facts.frame))
}

pub fn key_window(pid: u32) -> Option<Rect> {
    window(pid, None)?.frame()
}

pub fn pointer() -> Option<Point> {
    with(|now| Some((now.cursor.0.into(), now.cursor.1.into())))
}

/// The innermost thing at a place, which the tests list last.
pub fn hit(target: &Target, at: Point) -> Option<Node> {
    with(|now| {
        let there = |part: &Part| part.pid == target.app.pid && part.facts.frame.has(at) && part.shortcut.is_none();
        (1..now.parts.len()).rev().find(|i| there(&now.parts[*i])).map(Node)
    })
}

/// Asking an app of the tests takes three looks until its page is there.
pub fn switch_tree(pid: u32, _kind: Kind, on: bool) -> bool {
    with(|now| {
        let name = app_of(now, pid).map_or("nobody".into(), |app| app.name);
        now.trees.push(format!("{name} {}", if on { "tells" } else { "stops" }));
    });
    true
}

pub fn has_page(_target: &Target) -> bool {
    with(|now| {
        now.trees.push("not yet".into());
        now.trees.len() > 3
    })
}

pub fn focused(pid: u32) -> Option<Node> {
    find(|part| part.pid == pid && part.facts.focused)
}

pub fn open_menu(pid: u32) -> Option<Node> {
    find(|part| part.pid == pid && part.inside == 0 && part.facts.role == "AXMenu")
}

pub fn menu_bar(pid: u32) -> Option<Node> {
    find(|part| part.pid == pid && part.facts.role == "AXMenuBar")
}

pub fn click(target: &Target, at: Point, button: Button, nth: u32, _modifiers: &[Modifier]) -> Result<(), String> {
    with(|now| {
        now.click_board(at);
        now.deliver(Some(target.app.clone()), &format!("posted {button:?} click {nth} at {} {}", at.0, at.1));
    });
    Ok(())
}

/// The window with the board in it.
pub fn picture(_window: i64, screen: ScreenGeom, (width, height): (u32, u32)) -> Result<Frame, String> {
    let board = with(|now| {
        now.looks += 1;
        now.board.clone().map(|board| Board { frame: now.looks, ..board })
    });
    let rgba = board.ok_or("the system gives no picture of it")?.picture(screen, (width, height));
    Ok(Frame { seq: 0, width, height, rgba, tiles: Arc::from([]), screen })
}

pub fn copy(text: &str) {
    with(|now| now.got.push(format!("copied {text:?}")));
}

pub fn has_key(c: char) -> bool {
    c.is_ascii()
}

pub fn character(pid: u32, c: char) -> Result<(), String> {
    key(pid, &c.to_string(), &[])
}

pub fn key(pid: u32, name: &str, modifiers: &[Modifier]) -> Result<(), String> {
    let held: String = modifiers.iter().map(|m| format!("{m:?}+")).collect();
    with(|now| {
        let app = app_of(now, pid);
        now.type_on_board(name);
        let is_box = |part: &&mut Part| part.pid == pid && part.facts.focused && !part.offers.is_empty();
        if let Some(part) = now.parts.iter_mut().find(is_box) {
            part.letters += &name.to_lowercase();
            let fits = part.offers.iter().find(|offer| offer.to_lowercase().starts_with(&part.letters));
            part.facts.value = fits.map(|offer| offer.to_string()).or(part.facts.value.take());
        }
        now.deliver(app, &format!("posted {held}{name}"));
    });
    Ok(())
}

pub fn wheel(target: &Target, _at: Point, dx: i32, dy: i32) -> Result<(), String> {
    with(|now| now.deliver(Some(target.app.clone()), &format!("posted scroll {dx} {dy}")));
    Ok(())
}

pub fn open_url(url: &str, app: Option<&str>, front: bool, go_on: &dyn Fn() -> bool) -> Result<(App, How), String> {
    open(Path::new(url), app.or(Some("Browser")), front, go_on)
}

pub fn open(path: &Path, app: Option<&str>, front: bool, _go_on: &dyn Fn() -> bool) -> Result<(App, How), String> {
    with(|now| {
        let app = now.apps.iter().map(|(known, _)| known).find(|known| known.is(app.unwrap_or("Finder"))).cloned();
        let app = app.ok_or("no app opens it")?;
        if front {
            now.keyboard = Some(app.pid);
        }
        now.deliver(Some(app.clone()), &format!("opened {}", path.display()));
        Ok((app, How::Done))
    })
}

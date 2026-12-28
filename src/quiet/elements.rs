//! What a person could click or type into in a window, with a number for each that a click can name.

use super::desk::{self, Node};
use super::trees::Trees;
use super::{CLIMB, Facts, Fault, GONE, Kind, Point, Rect, Spot, Target, Wants};
use crate::hand::Called;
use crate::hub::{ScreenGeom, lock};
use crate::input::{ActError, BAR, desktop, is_bar, running};
use serde::Serialize;
use std::collections::VecDeque;
use std::sync::Mutex;
use std::thread::sleep;
use std::time::{Duration, Instant};

/// The most that one answer lists, and the most that are looked at to find them.
const MOST: usize = 250;
const LOOKED_AT: usize = 6000;
/// How long a window is looked at. The Mac answers so soon that the number of controls is limit enough.
const LOOKS: Duration = match () {
    () if cfg!(test) => Duration::from_millis(300),
    () if cfg!(target_os = "macos") => Duration::MAX,
    () => Duration::from_millis(1500),
};
/// A browser shows a page before it names what is in it. The names are waited for this long at most, and are all there once
/// two looks with this pause between them find as many.
const NAMED: Duration = Duration::from_millis(1000);
const AGAIN: Duration = Duration::from_millis(50);
/// How many numbers stay good. The oldest is forgotten first.
const KEPT: usize = 4000;
/// How much of a value is told, and of a text that stands in a window.
const VALUE: usize = 80;
/// Of a window that does not show what a step has named, so many things are told instead, with names up to so long.
const TOLD: usize = 40;
const NAME: usize = 60;
pub const ABSENT: &str = "shows no control called";
const LONG: usize = 600;
/// More than all displays together.
const EVERYWHERE: Rect = Rect { x: -1e6, y: -1e6, w: 2e6, h: 2e6 };
/// What can be filled in. The rows of a table on a page are listed as a whole, and of what lies in them only these.
pub const FILLED: [&str; 7] = ["field", "combobox", "menu", "checkbox", "radio", "slider", "stepper"];
/// What a text can go into, a choice among them.
const TEXTS: [&str; 3] = ["field", "combobox", "menu"];
/// Controls whose tops are this close stand in one line.
const LINE: f64 = 8.0;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Listed {
    pub id: u64,
    pub role: &'static str,
    pub label: String,
    pub value: Option<String>,
    /// What one can choose in it by typing one of them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<String>,
    /// The part of it that can be seen, on the desktop.
    #[serde(skip)]
    pub place: Rect,
    pub enabled: bool,
    pub focused: bool,
    /// It belongs to the page in a browser, and not to the browser.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub page: bool,
}

/// A control in a window: what it says, its kind, the part of it that can be seen, and whether it lies in a page.
type Found = (Node, Facts, &'static str, Rect, bool);

struct Known {
    id: u64,
    node: Node,
    /// Quicker to compare than the nodes themselves.
    hash: usize,
    target: Target,
    role: &'static str,
    facts: Facts,
}

/// A window with what can be used in it.
pub struct Window {
    pub app: String,
    pub number: i64,
    pub title: String,
    pub frame: Rect,
    pub elements: Vec<Listed>,
    /// The app was so slow to answer that not everything was looked at.
    pub is_partial: bool,
}

/// A window and where it is.
pub struct Seen {
    pub number: i64,
    pub pid: u32,
    pub place: ScreenGeom,
}

/// The window in which this app works, or without a name the app in front.
fn window(app: Option<&str>) -> Result<Target, ActError> {
    let app = match app {
        Some(name) => running(name)?,
        None => desktop::keyboard_target().map_err(|e| ActError::new(409, e))?,
    };
    if is_bar(&app) {
        return Err(ActError::new(409, BAR));
    }
    super::target(&app, None).map_err(|no| match no {
        super::No::NeedsFront(why) => ActError::new(409, why),
        super::No::Refused(e) => e,
    })
}

#[derive(Default)]
pub struct Elements {
    pub(super) trees: Trees,
    kept: Mutex<(u64, VecDeque<Known>)>,
}

impl Elements {
    /// Eyeline ends.
    pub fn end(&self) {
        self.trees.end();
    }

    /// Somebody will ask for this app in a moment, or without a name for the one in front. Waits for nothing.
    pub fn wake(&self, app: Option<&str>) -> Result<(), ActError> {
        desk::may_look().map_err(|e| ActError::new(409, e))?;
        let target = window(app)?;
        desk::may_use(&target.app).map_err(|e| ActError::new(409, e))?;
        self.trees.wake(&target);
        Ok(())
    }

    /// The same for a page that has only just opened.
    pub fn of_page(&self, app: Option<&str>) -> Result<Window, ActError> {
        let (began, mut last) = (Instant::now(), 0);
        loop {
            let window = self.of(app, false)?;
            let now = window.elements.iter().filter(|one| one.page).count();
            if (now > 0 && now == last) || began.elapsed() >= NAMED {
                return Ok(window);
            }
            last = now;
            sleep(AGAIN);
        }
    }

    /// What the window in which this app works shows, or without a name the app in front.
    pub fn of(&self, app: Option<&str>, only_tabs: bool) -> Result<Window, ActError> {
        desk::may_look().map_err(|e| ActError::new(409, e))?;
        let target = window(app)?;
        desk::may_use(&target.app).map_err(|e| ActError::new(409, e))?;
        let (elements, is_partial) = self.look(&target, only_tabs).map_err(|e| ActError::new(409, e))?;
        let title = desk::window_of(&target).and_then(|window| window.facts().ok()).unwrap_or_default().label;
        Ok(Window { app: target.app.name, number: target.window, title, frame: target.frame, elements, is_partial })
    }

    /// Whether these words stand anywhere in the window in which this app works, also in what cannot be clicked, such as
    /// "Export finished".
    pub fn says(&self, app: &str, words: &str) -> Result<bool, ActError> {
        desk::may_look().map_err(|e| ActError::new(409, e))?;
        let target = window(Some(app))?;
        desk::may_use(&target.app).map_err(|e| ActError::new(409, e))?;
        let nothing = || ActError::new(409, format!("{} has no window to look at", target.app.name));
        let window = desk::window_of(&target).ok_or_else(nothing)?;
        self.trees.page(&target, &|| true);
        Ok(shows(window, &words.trim().to_lowercase()))
    }

    /// What stands in the window in which this app works, line by line, or without a name in the app in front. What it holds in
    /// its fields is told with the controls.
    pub fn texts(&self, app: Option<&str>) -> Result<Vec<String>, ActError> {
        desk::may_look().map_err(|e| ActError::new(409, e))?;
        let target = window(app)?;
        desk::may_use(&target.app).map_err(|e| ActError::new(409, e))?;
        self.trees.page(&target, &|| true);
        Ok(desk::window_of(&target).map_or_else(Vec::new, |window| lines(window, target.frame)))
    }

    /// The same window, to take its picture.
    pub fn in_picture(&self, app: &str) -> Result<Seen, ActError> {
        let target = window(Some(app))?;
        let name = &target.app.name;
        if target.window == 0 {
            return Err(ActError::new(409, format!("{name} has no window to take a picture of")));
        }
        if let Some(how) = desk::put_away(&target) {
            return Err(ActError::new(409, format!("the window of {name} is {how}, so there is no picture of it")));
        }
        let Rect { x, y, w, h } = target.frame;
        let place = ScreenGeom { x: x as i32, y: y as i32, width: w.round() as u32, height: h.round() as u32 };
        Ok(Seen { number: target.window, pid: target.app.pid, place })
    }

    /// Everything in a window that a person could use, in the order in which they would read it. With `only_tabs`,
    /// only its tabs, for which the page below them is not looked at.
    pub fn list(&self, target: &Target, only_tabs: bool) -> Result<Vec<Listed>, String> {
        self.look(target, only_tabs).map(|(elements, _)| elements)
    }

    /// The same, and whether the app was too slow for all of it.
    fn look(&self, target: &Target, only_tabs: bool) -> Result<(Vec<Listed>, bool), String> {
        let window = desk::window_of(target).ok_or_else(|| format!("{} has no window to look at", target.app.name))?;
        let mut found = Vec::new();
        if !only_tabs {
            self.trees.page(target, &|| true);
        }
        let mut is_partial = !walk(&window, target.frame, only_tabs, &mut found);
        if only_tabs && found.is_empty() && matches!(target.kind, Kind::Chromium { .. }) {
            self.trees.page(target, &|| true);
            is_partial = !walk(&window, target.frame, only_tabs, &mut found);
        }
        if !only_tabs
            && !found.iter().any(|(_, _, role, ..)| *role == "menuitem")
            && let Some(menu) = desk::open_menu(target.app.pid)
            && let Some(frame) = menu.frame()
        {
            let mut more = Vec::new();
            is_partial |= !walk(&menu, frame, false, &mut more);
            more.retain(|(node, ..)| !found.iter().any(|(known, ..)| known == node));
            found.append(&mut more);
        }
        // Lines from the top, and in each line from the left. The lines are cut once, so that the order is a true one.
        found.sort_by(|(.., a, _), (.., b, _)| a.y.total_cmp(&b.y));
        let (mut line, mut top) = (0, f64::MIN);
        let mut lines: Vec<_> = found
            .into_iter()
            .map(|(node, facts, role, place, page)| {
                if place.y - top > LINE {
                    (line, top) = (line + 1, place.y);
                }
                (line, node, facts, role, place, page)
            })
            .collect();
        lines.sort_by(|a, b| a.0.cmp(&b.0).then(a.4.x.total_cmp(&b.4.x)));
        lines.truncate(MOST);
        let mut kept = lock(&self.kept);
        let listed = lines
            .into_iter()
            .map(|(_, node, facts, role, place, page)| {
                let value = if facts.is_secret() { None } else { facts.value.clone() };
                let choices = if role == "menu" { desk::choices(&node) } else { Vec::new() };
                Listed {
                    choices: choices.iter().map(|choice| choice.trim().chars().take(VALUE).collect()).collect(),
                    role,
                    label: facts.label.trim().to_string(),
                    value: value.filter(|v| !v.is_empty()).map(|v| v.chars().take(VALUE).collect()),
                    place,
                    page,
                    enabled: facts.enabled,
                    focused: facts.focused || (role == "tab" && is_on(&facts)),
                    id: number(&mut kept, node, target, role, facts),
                }
            })
            .collect();
        Ok((listed, is_partial))
    }

    /// The control with this number, if it is still what it was when it was listed.
    pub fn find(&self, id: u64) -> Result<Spot, ActError> {
        let gone = || ActError::new(409, format!("element {id} is not known; list the elements again"));
        let (node, target, role, was) = {
            let kept = lock(&self.kept);
            let known = kept.1.iter().find(|known| known.id == id).ok_or_else(gone)?;
            (known.node.clone(), known.target.clone(), known.role, known.facts.clone())
        };
        // The AI goes on from what is there now, as for a name that is not there.
        let not_it = |why: &str| {
            let all = self.list(&target, false).unwrap_or_default();
            ActError {
                look: true,
                ..ActError::new(409, format!("STOPPED: {why}. {} shows {}.", target.app.name, told(&all)))
            }
        };
        let now = node.facts().map(|facts| labelled(&node, facts)).map_err(|fault| match fault {
            Fault::Gone => not_it(GONE),
            Fault::Perhaps => ActError::new(409, format!("{} does not answer", target.app.name)),
            Fault::No(why) => ActError::new(409, why),
        })?;
        // A list may give the same row to another entry.
        if now.role != was.role || (now.label != was.label && !was.is_text()) {
            return Err(not_it(&format!("element {id} is another one by now, so nothing was done")));
        }
        let target = desk::target_of(&node, &target).ok_or_else(|| not_it(GONE))?;
        let seen = now.frame.within(&target.frame);
        let label = now.label.trim().to_string();
        let called = (!label.is_empty() && !now.is_secret()).then_some(Called { role, label });
        // An open menu can lie outside of its window.
        Ok(Spot { at: if seen.is_empty() { now.frame } else { seen }.middle(), target, node: Some(node), called })
    }

    /// The control at a place of this window, as it would be listed.
    pub fn at(target: &Target, at: Point) -> Option<(Called, Facts)> {
        let mut node = desk::hit(target, at)?;
        for _ in 0..CLIMB {
            let (facts, parent) = (node.facts().ok()?, node.parent());
            let inside = parent.as_ref().and_then(|parent| parent.facts().ok()).map(|facts| facts.role);
            if let Some(role) = role_of(&facts, inside.as_deref().unwrap_or_default()) {
                let facts = labelled(&node, facts);
                return Some((Called { role, label: facts.label.trim().to_string() }, facts));
            }
            node = parent?;
        }
        None
    }

    /// The one control in this window that says `name`. `role` is what the AI calls its kind.
    pub fn named(&self, target: &Target, name: &str, role: Option<&str>, wants: Wants) -> Result<Spot, ActError> {
        let wanted = name.trim().to_lowercase();
        let role = role.and_then(kind_of);
        let list = |only_tabs: bool| self.list(target, only_tabs).map_err(|e| ActError::new(409, e));
        let mut all = list(role == Some("tab"))?;
        if role
            .is_some_and(|role| !all.iter().any(|one| one.role == role && one.label.to_lowercase().contains(&wanted)))
        {
            // An AI that has not seen the window guesses the kind. A name that is right to the letter counts more.
            if role == Some("tab") {
                all = list(false)?;
            }
            let takes = |one: &&Listed| wants != Wants::Text || TEXTS.contains(&one.role);
            let same = all.iter().filter(|one| one.label.to_lowercase() == wanted).filter(takes);
            if let [one] = same.collect::<Vec<_>>()[..] {
                return self.find(one.id);
            }
        }
        let of_role = |found: &&Listed| role.is_none_or(|role| role == found.role);
        let says = |is_whole: bool, kinds: &[&str]| -> Vec<&Listed> {
            let is_kind = |found: &&Listed| kinds.is_empty() || kinds.contains(&found.role);
            let is_it = |label: String| if is_whole { label == wanted } else { label.contains(&wanted) };
            all.iter().filter(of_role).filter(is_kind).filter(|found| is_it(found.label.to_lowercase())).collect()
        };
        // Whoever types "Rice" means the field of that row, and not the row, although that is called exactly so.
        let texts: &[&str] = if wants == Wants::Text { &TEXTS } else { &[] };
        let tries = [(true, texts), (false, texts), (true, &[]), (false, &[])];
        let found = tries.map(|(is_whole, kinds)| says(is_whole, kinds)).into_iter().find(|found| !found.is_empty());
        let found = found.unwrap_or_default();
        match found.as_slice() {
            // Whoever named it has not seen the window, or it has changed.
            [] => {
                let why = format!("STOPPED: {} {ABSENT} {name:?}. It shows {}.", target.app.name, told(&all));
                Err(ActError { look: true, ..ActError::new(409, why) })
            }
            [one] => self.find(one.id),
            many => {
                let some: Vec<_> = many.iter().take(6).map(|f| format!("{} {} {:?}", f.id, f.role, f.label)).collect();
                let many = many.len();
                Err(ActError::new(
                    409,
                    format!("{many} controls match {name:?}; name one by its number: {}", some.join(", ")),
                ))
            }
        }
    }
}

/// What a window shows, for whoever asked for something that is not there.
fn told(all: &[Listed]) -> String {
    let shown = |one: &&Listed| one.enabled && !one.label.trim().is_empty() && one.label.chars().count() <= NAME;
    let mut told: Vec<_> = all.iter().filter(shown).map(|one| format!("{} {:?}", one.role, one.label)).collect();
    told.dedup();
    told.truncate(TOLD);
    if told.is_empty() { "nothing that can be used".into() } else { told.join(", ") }
}

/// The same control keeps its number.
fn number(kept: &mut (u64, VecDeque<Known>), node: Node, target: &Target, role: &'static str, facts: Facts) -> u64 {
    let (last, known) = kept;
    let hash = node.hash();
    if let Some(known) = known.iter_mut().find(|known| known.hash == hash && known.node == node) {
        (known.role, known.facts) = (role, facts);
        return known.id;
    }
    *last += 1;
    if known.len() >= KEPT {
        known.pop_front();
    }
    known.push_back(Known { id: *last, node, hash, target: target.clone(), role, facts });
    *last
}

/// Collect what can be used in a window. False if the app was so slow that the time ran out before the end.
fn walk(window: &Node, view: Rect, only_tabs: bool, found: &mut Vec<Found>) -> bool {
    // Level by level, so that a long page does not keep the toolbar and the tabs out of the list.
    let mut open = VecDeque::from([(window.clone(), view, String::new(), false, false)]);
    let (mut left, began) = (LOOKED_AT, Instant::now());
    while let Some((node, view, inside, page, mut row)) = open.pop_front() {
        left -= 1;
        if began.elapsed() >= LOOKS {
            return false;
        }
        if left == 0 || found.len() >= MOST * 2 {
            break;
        }
        let Ok(facts) = node.facts() else { continue };
        // An open menu can lie outside of its window.
        let view = if facts.role == "AXMenu" { facts.frame } else { view };
        let seen = facts.frame.within(&view);
        // A group may be empty and hold something all the same, but nothing that is seen lies in what is out of view.
        if seen.is_empty() && facts.frame != Rect::default() && node != *window {
            continue;
        }
        let role = role_of(&facts, &inside);
        let is_content = matches!(facts.role.as_str(), "AXWebArea" | "AXTable" | "AXOutline" | "AXBrowser");
        if only_tabs && is_content {
            continue;
        }
        let holds_view = matches!(facts.role.as_str(), "AXScrollArea" | "AXWebArea" | "AXWindow");
        let mut view = if holds_view && !seen.is_empty() { seen } else { view };
        if let Some(role) = role
            && !seen.is_empty()
        {
            if (!only_tabs || role == "tab") && (!row || FILLED.contains(&role)) {
                found.push((node.clone(), labelled(&node, facts.clone()), role, seen, page));
            }
            if role == "combobox" && desk::is_open_box(&node) {
                // The list of a box can lie outside of the window too.
                view = EVERYWHERE;
            } else if role == "row" && page {
                row = true;
            } else if role != "menu" {
                // What lies in a button is its picture and its words.
                continue;
            }
        }
        let kind = facts.role;
        let page = page || kind == "AXWebArea";
        open.extend(node.children(&kind).into_iter().map(|child| (child, view, kind.clone(), page, row)));
    }
    true
}

fn shows(window: Node, words: &str) -> bool {
    let (mut open, mut left, began) = (VecDeque::from([window]), LOOKED_AT, Instant::now());
    while let Some(node) = open.pop_front() {
        left -= 1;
        if left == 0 || began.elapsed() >= LOOKS {
            break;
        }
        let Ok(facts) = node.facts() else { continue };
        let has = |text: &str| text.to_lowercase().contains(words);
        if has(&facts.label) || (!facts.is_secret() && facts.value.as_deref().is_some_and(has)) {
            return true;
        }
        open.extend(node.children(&facts.role));
    }
    false
}

/// The words that can be seen in a window, from the top, those side by side in one line.
fn lines(window: Node, frame: Rect) -> Vec<String> {
    let (mut open, mut left, began) = (VecDeque::from([window]), LOOKED_AT, Instant::now());
    let mut found: Vec<(Rect, String)> = Vec::new();
    while let Some(node) = open.pop_front() {
        left -= 1;
        if left == 0 || began.elapsed() >= LOOKS {
            break;
        }
        let Ok(facts) = node.facts() else { continue };
        let place = facts.frame.within(&frame);
        if facts.role == "AXStaticText" && !place.is_empty() {
            let words = facts.value.as_deref().filter(|value| !value.trim().is_empty()).unwrap_or(&facts.label).trim();
            if !words.is_empty() {
                found.push((place, words.chars().take(LONG).collect()));
            }
            continue;
        }
        open.extend(node.children(&facts.role));
    }
    found.sort_by(|(a, _), (b, _)| a.y.total_cmp(&b.y));
    let mut lines: Vec<Vec<(Rect, String)>> = Vec::new();
    for (place, words) in found {
        match lines.last_mut() {
            Some(line) if place.y - line[0].0.y <= LINE => line.push((place, words)),
            _ => lines.push(vec![(place, words)]),
        }
    }
    let in_one = |mut line: Vec<(Rect, String)>| {
        line.sort_by(|(a, _), (b, _)| a.x.total_cmp(&b.x));
        line.into_iter().map(|(_, words)| words).collect::<Vec<_>>().join(" | ")
    };
    lines.into_iter().take(MOST).map(in_one).collect()
}

/// The word for something that a person can use, or none for everything else.
/// The kind that an AI means by this word, as `role_of` calls it. A word that is no kind here says nothing.
pub(super) fn kind_of(role: &str) -> Option<&'static str> {
    const KINDS: [&str; 14] = [
        "button",
        "link",
        "tab",
        "field",
        "combobox",
        "checkbox",
        "radio",
        "menu",
        "menuitem",
        "slider",
        "stepper",
        "disclosure",
        "row",
        "color",
    ];
    let word: String = role.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    match word.as_str() {
        "textfield" | "textbox" | "textarea" | "searchfield" | "searchbox" | "input" | "text" => Some("field"),
        "radiobutton" => Some("radio"),
        "dropdown" | "popup" | "popupbutton" | "menubutton" | "select" => Some("menu"),
        _ => KINDS.into_iter().find(|kind| *kind == word),
    }
}

pub(super) fn role_of(facts: &Facts, inside: &str) -> Option<&'static str> {
    if facts.subrole == "AXTabButton" || (inside == "AXTabGroup" && facts.role == "AXRadioButton") {
        return Some("tab");
    }
    // On Windows the menus of a window lie in it, closed as they are.
    if inside == "AXMenuBar" && facts.role == "AXMenuItem" {
        return Some("menu");
    }
    Some(match facts.role.as_str() {
        "AXButton" => "button",
        "AXLink" => "link",
        "AXTextField" | "AXTextArea" | "AXSearchField" => "field",
        "AXComboBox" => "combobox",
        "AXCheckBox" => "checkbox",
        "AXRadioButton" => "radio",
        "AXPopUpButton" | "AXMenuButton" => "menu",
        "AXMenuItem" => "menuitem",
        "AXSlider" => "slider",
        "AXIncrementor" => "stepper",
        "AXDisclosureTriangle" => "disclosure",
        "AXRow" => "row",
        "AXColorWell" => "color",
        _ => return None,
    })
}

fn is_on(facts: &Facts) -> bool {
    facts.selected || matches!(facts.value.as_deref(), Some("1"))
}

/// Many controls have their words in a part of them, such as a row in its cell.
fn labelled(node: &Node, mut facts: Facts) -> Facts {
    if facts.is_text() || !facts.label.trim().is_empty() {
        return facts;
    }
    let mut open = VecDeque::from([node.clone()]);
    let mut left = 12;
    while let Some(node) = open.pop_front() {
        for part in node.children("") {
            left -= 1;
            if left == 0 {
                return facts;
            }
            let Ok(inside) = part.facts() else { continue };
            let is_words = inside.role == "AXStaticText" || inside.is_text();
            let words = inside.value.filter(|_| is_words && inside.subrole != "AXSecureTextField");
            let words = words.unwrap_or(inside.label);
            if !words.trim().is_empty() {
                facts.label = words;
                return facts;
            }
            open.push_back(part);
        }
    }
    facts
}

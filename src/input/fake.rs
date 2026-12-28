//! A fake desktop. As on macOS 27, a click on an app in the background neither brings it forward nor gives
//! it the keyboard.

use super::{Button, Modifier};
use crate::apps::{App, BUTTONS, Hit, KEYS};
use crate::hub::{ScreenGeom, lock};
use crate::quiet::desk::Part;
use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

type Change = Box<dyn FnOnce(&mut Desktop) + Send>;

/// How wide a square of the board is.
const SQUARE: i32 = 40;

/// Squares that an app draws itself. What is typed goes into the one that was clicked last.
#[derive(Clone, Default)]
pub struct Board {
    /// Clicks that are sent to it go by.
    pub deaf: bool,
    pub chosen: (i32, i32),
    pub holds: BTreeMap<(i32, i32), String>,
    /// What it shows in red, because it is wrong.
    pub wrong: &'static str,
    /// It turns red only so long after it was typed, in this colour if a test says so.
    pub late: Duration,
    pub since: BTreeMap<(i32, i32), Instant>,
    pub tone: Option<[u8; 3]>,
    /// A message lies on it, or opens when this is typed.
    pub message: bool,
    pub opens: Option<&'static str>,
    /// A list hangs below the chosen square.
    pub list: bool,
    /// The seconds of a clock in the corner.
    pub clock: u32,
    /// Until then a wave goes over it: a part of the digits is larger, and every moment another one.
    pub waves: Option<Instant>,
    /// Thick lines go through it as in a table, and these rows are marked until then: white digits on blue, without lines.
    pub table: bool,
    pub marks: Option<(Range<i32>, Instant)>,
    /// What stands in these squares, from the first column and row to the last, cannot be seen until then. So it is halfway
    /// between dark letters on white and white ones on blue.
    pub fades: Option<([i32; 4], Instant)>,
    /// A banner lies over these rows, from the third column on, until it is taken away.
    pub banner: Option<Range<i32>>,
    /// So much is done since then: a face and a line about it in the corner, and scraps of paper that fall. All of it goes again
    /// by itself.
    pub cheers: Option<Instant>,
    /// What stands in these squares turns on a dark ground since then, one after the other, because they are complete.
    pub turns: Option<([i32; 4], Instant)>,
    /// Something in words, at this place and in this colour.
    pub note: Option<((i32, i32), [u8; 3])>,
    /// A frame in this colour lies around the chosen square.
    pub ring: Option<[u8; 3]>,
    /// The whole cell of a wrong entry is red, and not what stands in it.
    pub red_cells: Option<[u8; 3]>,
    /// Boxes in one colour, or only lines of text in it, over everything else, the last one on top.
    pub over: Vec<([i32; 4], [u8; 3], bool)>,
    /// Films play here, each from its left top corner to its right bottom one, with another picture at every look.
    pub films: Vec<[i32; 4]>,
    pub frame: usize,
}

/// The digits, five dots across and seven down.
const DIGITS: [[u8; 7]; 10] = [
    [14, 17, 19, 21, 25, 17, 14],
    [4, 12, 4, 4, 4, 4, 14],
    [14, 17, 1, 2, 4, 8, 31],
    [31, 2, 4, 2, 1, 17, 14],
    [2, 6, 10, 18, 31, 2, 2],
    [31, 16, 30, 1, 1, 17, 14],
    [6, 8, 16, 30, 17, 17, 14],
    [31, 1, 2, 4, 8, 8, 8],
    [14, 17, 17, 14, 17, 17, 14],
    [14, 17, 17, 15, 1, 2, 12],
];

impl Board {
    fn click(&mut self, (x, y): (f64, f64)) {
        if !self.deaf {
            self.chosen = (x as i32 / SQUARE, y as i32 / SQUARE);
        }
    }

    fn take(&mut self, text: &str) {
        match text {
            "right" => self.chosen.0 += 1,
            _ if text.len() == 1 => {
                self.message |= self.opens == Some(text);
                self.since.insert(self.chosen, Instant::now());
                self.holds.insert(self.chosen, text.into());
            }
            _ => {}
        }
    }

    /// The colour at a point of the desktop.
    fn color(&self, (x, y): (i32, i32)) -> [u8; 3] {
        const INK: [u8; 3] = [52, 72, 97];
        // Whether a digit whose corner is there covers this point, with dots so large.
        let is_on = |digit: char, (left, top): (i32, i32), dot: i32| {
            let (across, down) = ((x - left).div_euclid(dot), (y - top).div_euclid(dot));
            let rows = digit.to_digit(10).map_or([31; 7], |digit| DIGITS[digit as usize]);
            (0..5).contains(&across) && (0..7).contains(&down) && rows[down as usize] >> (4 - across) & 1 == 1
        };
        let square = (x / SQUARE, y / SQUARE);
        // Lines of text, as in a message or in a list.
        let is_text = |line: i32| {
            line % 24 < 10 && is_on(char::from(b'0' + (x / 12 % 10) as u8), (x / 12 * 12, y - line % 24), 1)
        };
        if self
            .films
            .iter()
            .any(|[left, top, right, bottom]| (*left..*right).contains(&x) && (*top..*bottom).contains(&y))
        {
            let dot = (x / 4 * 7 + y / 4 * 13 + self.frame as i32 * 5) % 11;
            return if dot < 5 { INK } else { [255; 3] };
        }
        let is_over = |([left, top, right, bottom], _, is_words): &&([i32; 4], [u8; 3], bool)| {
            (*left..*right).contains(&x) && (*top..*bottom).contains(&y) && (!is_words || is_text(y - top))
        };
        if let Some((_, color, _)) = self.over.iter().rev().find(is_over) {
            return *color;
        }
        if self.message && (200..440).contains(&x) && (60..300).contains(&y) {
            return if is_text(y - 60) { INK } else { [255; 3] };
        }
        if let Some(((left, top), color)) = self.note
            && (left..left + 110).contains(&x)
            && (top..top + 10).contains(&y)
        {
            return if is_text(y - top) { color } else { [255; 3] };
        }
        if let Some(rows) = &self.banner
            && (120..440).contains(&x)
            && (rows.start * SQUARE + 4..rows.end * SQUARE - 4).contains(&y)
        {
            let line = y - rows.start * SQUARE - 16;
            return if (150..410).contains(&x) && (0..10).contains(&line) && is_text(line) {
                [255; 3]
            } else {
                [49, 90, 180]
            };
        }
        if let Some(color) = self.cheers.and_then(|since| cheer((x, y), since.elapsed().as_millis() as i32)) {
            return color;
        }
        let below = (self.chosen.1 + 1) * SQUARE;
        let across = self.chosen.0 * SQUARE;
        if self.list && (across..across + 200).contains(&x) && (below..below + 160).contains(&y) {
            return if is_text(y - below) { INK } else { [255; 3] };
        }
        if y < 56 {
            let digits = format!("{:04}", self.clock);
            let shown = digits.chars().zip(0..).any(|(digit, i)| is_on(digit, (400 + i * 14, 44), 2));
            return if shown { INK } else { [255; 3] };
        }
        let swells = |(column, row): (i32, i32)| {
            let left = self.waves.map_or(0, |until| until.saturating_duration_since(Instant::now()).as_millis() as i32);
            left > 0 && (column + 2 * row + left / 60) % 4 == 0
        };
        if let Some(([left, top, right, bottom], until)) = self.fades
            && (left..=right).contains(&square.0)
            && (top..=bottom).contains(&square.1)
            && Instant::now() < until
        {
            return [140, 160, 200];
        }
        let marks = self.marks.as_ref().filter(|(rows, until)| rows.contains(&square.1) && Instant::now() < *until);
        let ink = if marks.is_some() { [255; 3] } else { INK };
        // From three points for each dot to four.
        let (corner, dot) = if swells(square) { ((10, 5), 4) } else { ((12, 8), 3) };
        let edge = |at: i32| !(3..SQUARE - 2).contains(&(at % SQUARE));
        if let Some(color) = self.ring.filter(|_| square == self.chosen && (edge(x) || edge(y))) {
            return color;
        }
        // One square after the other shrinks and slants, dark first and pale later, for as long as the longest wave of a real page.
        if let Some(([left, top, right, bottom], since)) = self.turns
            && (left..=right).contains(&square.0)
            && (top..=bottom).contains(&square.1)
        {
            let passed = since.elapsed().as_millis() as i32 - ((square.0 - left) + (square.1 - top)) * 100;
            if (0..700).contains(&passed) {
                let (across, down) = (x % SQUARE - 20, y % SQUARE - 20);
                let half = 8 + passed / 60;
                let (a, b) = (across + down / 4, down - across / 4);
                let digit = self.holds.get(&square).and_then(|text| text.chars().next());
                let is_digit = digit.is_some_and(|digit| is_on(digit, (x - across - 5 + down / 4, y - down - 7), 2));
                return match a.abs() < half && b.abs() < half {
                    true if is_digit => [255; 3],
                    true => [120, 145, 205],
                    false => [255; 3],
                };
            }
        }
        if let (Some(color), Some(text)) = (self.red_cells, self.holds.get(&square))
            && self.wrong.contains(text.as_str())
        {
            let is_ink = text.chars().any(|digit| is_on(digit, (square.0 * SQUARE + 12, square.1 * SQUARE + 8), 3));
            return if is_ink { ink } else { color };
        }
        if let Some(text) = self.holds.get(&square)
            && let Some(digit) = text.chars().next()
            && is_on(digit, (square.0 * SQUARE + corner.0, square.1 * SQUARE + corner.1), dot)
        {
            let is_told = self.since.get(&square).is_none_or(|since| since.elapsed() >= self.late);
            return if self.wrong.contains(digit) && is_told { self.tone.unwrap_or([229, 92, 108]) } else { ink };
        }
        if marks.is_some() {
            return [49, 90, 180];
        }
        if self.table && (x % (SQUARE * 2) < 2 || y % (SQUARE * 2) < 2) {
            return INK;
        }
        if x % SQUARE == 0 || y % SQUARE == 0 {
            return [191, 198, 212];
        }
        match (square.0 == self.chosen.0, square.1 == self.chosen.1) {
            (true, true) => [187, 222, 251],
            (true, false) | (false, true) => [226, 235, 243],
            _ => [255; 3],
        }
    }

    /// The pixels of this part of the desktop, in a picture of this size.
    pub fn picture(&self, place: ScreenGeom, (w, h): (u32, u32)) -> Vec<u8> {
        let all =
            (0..place.height as i32).flat_map(|y| (0..place.width as i32).map(move |x| (place.x + x, place.y + y)));
        let points: Vec<u8> = all
            .flat_map(|at| {
                let [r, g, b] = self.color(at);
                [r, g, b, 255]
            })
            .collect();
        let mut pixels = Vec::new();
        let from = (place.width, place.height, points.as_slice());
        crate::encode::resize_rgba(&mut fast_image_resize::Resizer::new(), from, (w, h), &mut pixels).unwrap();
        pixels
    }
}

/// What a page shows in its corner when half of a board is done, so many milliseconds after that: scraps of paper in many
/// colours that fly apart and fall for 0.8 s, and for 1.3 s a round face with a red mouth over a line in words.
fn cheer((x, y): (i32, i32), passed: i32) -> Option<[u8; 3]> {
    const COLORS: [[u8; 3]; 6] =
        [[240, 60, 80], [250, 215, 70], [110, 220, 170], [250, 130, 200], [120, 200, 250], [230, 40, 60]];
    if passed < 800 {
        let is_on = |i: i32| {
            let (across, down) = ((i * 37 % 41 - 20) * passed / 200, (i * 53 % 29 - 18) * passed / 260);
            let at = (415 + across, 80 + down + passed * passed / 9000);
            (at.0..at.0 + 7).contains(&x) && (at.1..at.1 + 7).contains(&y)
        };
        if let Some(i) = (0..40).find(|i| is_on(*i)) {
            return Some(COLORS[(i % 6) as usize]);
        }
    }
    if !(80..1300).contains(&passed) {
        return None;
    }
    let (across, down) = (x - 415, y - 78);
    let is_round = |size: i32| across * across + down * down < size * size;
    // Its mouth opens and closes.
    if is_round(16) {
        let is_mouth = across.abs() < 9 && (4..8 + passed / 150 % 4).contains(&down);
        let is_eye = (across.abs() - 6).abs() < 2 && (-6..-2).contains(&down);
        return Some(if is_mouth {
            [205, 30, 50]
        } else if is_eye {
            [70, 45, 30]
        } else {
            [252, 200, 60]
        });
    }
    ((350..476).contains(&x) && (96..114).contains(&y)).then(|| {
        let line = y - 100;
        let digit = DIGITS[(x / 12 % 10) as usize];
        let is_on = (0..7).contains(&line) && x % 12 < 5 && digit[line as usize] >> (4 - x % 12) & 1 == 1;
        if is_on { [40, 80, 180] } else { [255; 3] }
    })
}

pub struct Desktop {
    pub cursor: (i32, i32),
    /// Every running app and the stretch of the screen its window covers, front to back.
    pub apps: Vec<(App, Range<i32>)>,
    /// The app that receives keys, if the system says.
    pub keyboard: Option<u32>,
    pub password_field: bool,
    /// The app in front does not tell what has its keyboard.
    pub keeps_silent: bool,
    /// A menu is open and has the keyboard, although its app is not in front.
    pub menu_open: bool,
    /// The owner is moving the mouse or typing at this moment.
    pub owner_busy: bool,
    /// How often the system has counted a key and a mouse button going down.
    pub pressed: [u32; 2],
    /// The system has not come round to counting the agent's own presses yet.
    pub counts_late: bool,
    /// An app that is not running but can be started.
    pub installed: Option<&'static str>,
    /// Apps never come forward.
    pub stuck: bool,
    pub broken_button: bool,
    /// The owner moves the mouse here while the agent places the cursor.
    pub tug: Option<(i32, i32)>,
    /// Happens while the next text is on its way or the next app starts.
    pub meanwhile: Option<Change>,
    /// Happens right after the next key or press.
    pub next: Option<Change>,
    /// A started app comes forward although nobody asked for that.
    pub pushy: bool,
    /// Who was asked to tell what its pages hold, and how often it was looked for.
    pub trees: Vec<String>,
    /// What the apps tell of their windows and controls. The first is nothing.
    pub parts: Vec<Part>,
    /// No event can be sent to an app that is not in front.
    pub like_windows: bool,
    /// The system keeps this app to itself.
    pub as_administrator: Option<u32>,
    /// How long the apps take to say something about a control.
    pub slow: Duration,
    /// How often they were asked for that.
    pub asked: usize,
    pub board: Option<Board>,
    /// How often somebody looked at a part of it.
    pub looks: usize,
    held: Vec<Modifier>,
    /// What every app received, in order.
    pub got: Vec<String>,
}

pub static DESKTOP: Mutex<Desktop> = Mutex::new(Desktop::new(Vec::new()));

/// The tests share the desktop, so they run one at a time.
static SERIAL: Mutex<()> = Mutex::new(());

/// A desktop with these windows, front to back. The first app has the keyboard; process ids count from 1.
pub fn desktop(windows: &[(&str, Range<i32>)]) -> MutexGuard<'static, ()> {
    let turn = lock(&SERIAL);
    let app = |(i, (name, _)): (usize, &(&str, Range<i32>))| App {
        name: name.to_string(),
        bundle_id: Some(format!("test.{name}")),
        pid: i as u32 + 1,
    };
    let apps = windows.iter().enumerate().map(|w| (app(w), w.1.1.clone())).collect();
    *lock(&DESKTOP) = Desktop::new(apps);
    turn
}

impl Desktop {
    const fn new(apps: Vec<(App, Range<i32>)>) -> Desktop {
        Desktop {
            cursor: (0, 0),
            apps,
            keyboard: Some(1),
            password_field: false,
            keeps_silent: false,
            menu_open: false,
            owner_busy: false,
            pressed: [0; 2],
            counts_late: false,
            installed: None,
            stuck: false,
            broken_button: false,
            tug: None,
            meanwhile: None,
            next: None,
            pushy: false,
            trees: Vec::new(),
            parts: Vec::new(),
            like_windows: false,
            as_administrator: None,
            slow: Duration::ZERO,
            asked: 0,
            board: None,
            looks: 0,
            held: Vec::new(),
            got: Vec::new(),
        }
    }

    fn press(&mut self, kind: usize) {
        self.pressed[kind] += u32::from(!self.counts_late);
    }

    fn at(&self, x: i32) -> Option<App> {
        Some(self.apps.iter().find(|(_, window)| window.contains(&x))?.0.clone())
    }

    pub fn receive(&mut self, to: Option<App>, what: &str) {
        let held: String = self.held.iter().map(|m| format!("{m:?}+")).collect();
        self.got.push(format!("{} got {held}{what}", to.map_or("nobody".into(), |app| app.name)));
    }

    /// The board takes a click here, or a text.
    pub fn click_board(&mut self, at: (f64, f64)) {
        self.board.iter_mut().for_each(|board| board.click(at));
    }

    pub fn type_on_board(&mut self, text: &str) {
        self.board.iter_mut().for_each(|board| board.take(text));
    }

    pub fn deliver(&mut self, to: Option<App>, what: &str) {
        self.receive(to, what);
        if let Some(change) = self.next.take() {
            change(self);
        }
    }

    fn deliver_key(&mut self, what: &str) {
        let to = self.apps.iter().find(|(app, _)| Some(app.pid) == self.keyboard).map(|(app, _)| app.clone());
        self.deliver(to, what);
    }
}

pub fn at(x: f64, _y: f64) -> Result<Hit, String> {
    let app = lock(&DESKTOP).at(x.round() as i32).ok_or("the system does not say")?;
    Ok(Hit { app, needs_front: true })
}

pub fn keyboard_target() -> Result<App, String> {
    let now = lock(&DESKTOP);
    let app = now.apps.iter().find(|(app, _)| Some(app.pid) == now.keyboard);
    Ok(app.ok_or("the system does not say")?.0.clone())
}

pub fn front() -> Option<App> {
    let now = lock(&DESKTOP);
    let first = now.apps.first().filter(|_| now.menu_open).map(|(app, _)| app.clone());
    drop(now);
    first.or_else(|| keyboard_target().ok())
}

pub fn running(name: &str) -> Result<Option<App>, String> {
    Ok(lock(&DESKTOP).apps.iter().map(|(app, _)| app).find(|app| app.is(name)).cloned())
}

pub fn is_installed(name: &str) -> bool {
    lock(&DESKTOP).installed.is_some_and(|known| known.eq_ignore_ascii_case(name))
}

pub fn raise(app: &App, _point: Option<(f64, f64)>, go_on: &dyn Fn() -> bool) -> Result<(), String> {
    if !go_on() {
        return Err("nobody wants it any more".into());
    }
    let mut now = lock(&DESKTOP);
    if now.stuck {
        return Err(format!("{} did not come to the front", app.name));
    }
    now.apps.sort_by_key(|(other, _)| other.pid != app.pid);
    now.keyboard = Some(app.pid);
    Ok(())
}

pub fn has_window(app: &App) -> bool {
    lock(&DESKTOP).apps.iter().any(|(known, window)| known == app && !window.is_empty())
}

pub fn start(name: &str, front: bool, go_on: &dyn Fn() -> bool) -> Result<App, String> {
    let mut now = lock(&DESKTOP);
    let Some(name) = now.installed.filter(|known| known.eq_ignore_ascii_case(name)) else {
        return Err(format!("no app called {name:?} is installed"));
    };
    if let Some(change) = now.meanwhile.take() {
        change(&mut now);
    }
    drop(now);
    if !go_on() {
        return Err("nobody waits for it any more".into());
    }
    let mut now = lock(&DESKTOP);
    let app = App { name: name.into(), bundle_id: None, pid: now.apps.len() as u32 + 1 };
    if front || now.pushy {
        now.apps.insert(0, (app.clone(), 0..0));
        now.keyboard = Some(app.pid);
    } else {
        now.apps.push((app.clone(), 0..0));
    }
    Ok(app)
}

pub fn secure_input() -> bool {
    lock(&DESKTOP).password_field
}

pub fn may_be_secret() -> bool {
    let now = lock(&DESKTOP);
    now.password_field || now.keeps_silent
}

pub const COUNTS_OURS: bool = true;

pub fn hands_off() -> Duration {
    if lock(&DESKTOP).owner_busy { Duration::ZERO } else { Duration::from_secs(3600) }
}

pub fn presses() -> [u32; 2] {
    lock(&DESKTOP).pressed
}

pub struct Driver;

impl Driver {
    pub fn new() -> Result<Driver, String> {
        Ok(Driver)
    }

    pub fn location(&self) -> Result<(i32, i32), String> {
        Ok(lock(&DESKTOP).cursor)
    }

    pub fn goto(&mut self, x: f64, y: f64) -> Result<(), String> {
        let mut now = lock(&DESKTOP);
        let to = (x.round() as i32, y.round() as i32);
        now.cursor = now.tug.take().unwrap_or(to);
        if now.cursor == to { Ok(()) } else { Err("the cursor is not where it was put".into()) }
    }

    pub fn press(&mut self, button: Button, nth: u32) -> Result<(), String> {
        let mut now = lock(&DESKTOP);
        if now.broken_button {
            return Err("the button is broken".into());
        }
        now.press(BUTTONS);
        let at = (now.cursor.0.into(), now.cursor.1.into());
        now.click_board(at);
        let under = now.at(now.cursor.0);
        now.deliver(under, &format!("{button:?} press {nth}"));
        Ok(())
    }

    pub fn release(&mut self, button: Button, nth: u32) -> Result<(), String> {
        let mut now = lock(&DESKTOP);
        let under = now.at(now.cursor.0);
        now.receive(under, &format!("{button:?} release {nth}"));
        Ok(())
    }

    pub fn scroll(&mut self, dx: i32, dy: i32) -> Result<(), String> {
        let mut now = lock(&DESKTOP);
        let under = now.at(now.cursor.0);
        now.deliver(under, &format!("scroll {dx} {dy}"));
        Ok(())
    }

    pub fn text(&mut self, text: &str, pid: u32) -> Result<(), String> {
        let mut now = lock(&DESKTOP);
        if let Some(change) = now.meanwhile.take() {
            change(&mut now);
        }
        now.type_on_board(text);
        // Text goes straight to the app, so the system does not count it.
        let to = now.apps.iter().find(|(app, _)| app.pid == pid).map(|(app, _)| app.clone());
        now.deliver(to, &format!("{text:?}"));
        Ok(())
    }

    pub fn play_pause(&mut self) -> Result<(), String> {
        lock(&DESKTOP).receive(None, "the media key");
        Ok(())
    }

    pub fn key(&mut self, name: &str, _pid: u32) -> Result<(), String> {
        let mut now = lock(&DESKTOP);
        now.press(KEYS);
        now.deliver_key(name);
        Ok(())
    }

    pub fn hold(&mut self, modifiers: &[Modifier]) -> Result<(), String> {
        lock(&DESKTOP).held.extend(modifiers);
        Ok(())
    }

    pub fn let_go(&mut self) -> Result<(), String> {
        lock(&DESKTOP).held.clear();
        Ok(())
    }
}

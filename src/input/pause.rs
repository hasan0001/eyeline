//! A `wait` between two steps is over as soon as the window is ready, because no AI can know how long an app takes. Its time
//! is the longest one. Whenever it is not clear, it goes on.

use super::guard::{LETTER, LINE, LONGEST, Plan, line_of, look, own_part};
use super::{ActError, Do, Step};
use crate::quiet::{Kind, Rect, Target};
use crate::scene::{Block, Others, Scene, Strict, pieces};
use std::collections::{BTreeSet, VecDeque};
use std::time::{Duration, Instant};

/// The window is ready once it has rested for so long. What was asked for may still turn into something else: a page, the
/// window of an app that has only just started, what a search finds.
const RESTS: Duration = Duration::from_millis(250);
const LOADS: Duration = Duration::from_millis(600);
/// A file may open in another window than the one that is there.
const OPENS: Duration = Duration::from_secs(1);
const GLANCES: Duration = Duration::from_millis(40);
/// So often it is asked which window is meant, as a new one may have opened.
const ASKS: Duration = Duration::from_millis(100);
/// A part that goes on moving, such as a film, holds nobody up after this time, if it covers no more than this share of the
/// window. A film takes about 60 % of a small browser window. A page that is still building itself needs the time.
const BUILDS: Duration = Duration::from_secs(1);
const FILM: f64 = 0.7;
/// Fewer blocks than this with something in them are an empty window.
const SOME: usize = 4;

#[cfg(test)]
mod tests;

/// What a wait goes by: the step before it, and how its window looked then.
#[derive(Default)]
pub struct Pause {
    /// Nobody knows it at the beginning of a request.
    was: Option<(Option<Target>, Option<Scene>)>,
    loads: bool,
    opens: Option<Opens>,
    /// The step types this.
    typed: Option<Plan>,
    /// Where that goes, as far as it was known before the step.
    own: Option<Rect>,
}

/// What the step opens. It may be there already, and then nothing changes.
#[derive(Clone, Copy)]
enum Opens {
    App,
    File,
}

impl Pause {
    pub fn before(step: &Step, window: Option<Target>) -> Pause {
        let loads = match &step.what {
            Do::Click { .. } => true,
            Do::Key(key) => ["enter", "return"].contains(&key.to_lowercase().as_str()),
            Do::Type { text, .. } => text.ends_with(['\n', '\r']),
            _ => false,
        };
        let opens = match &step.what {
            Do::OpenApp { .. } => Some(Opens::App),
            Do::Open { .. } => Some(Opens::File),
            _ => None,
        };
        let mut plan = Plan::of(step);
        if let Do::Type { text, .. } = &step.what {
            plan.text = text.trim().into();
        }
        let typed = Some(plan).filter(|plan| plan.types && !plan.text.is_empty());
        let own = typed.as_ref().zip(window.as_ref()).and_then(|(plan, window)| own_lines(plan, window));
        let was = window.as_ref().and_then(|window| look(window, None));
        Pause { was: Some((window, was)), loads, opens, typed, own }
    }

    /// Wait until the window that `find` gives is ready, but no longer than `time`. `doze` sleeps, and ends the wait with an
    /// error when nobody wants it any more.
    pub fn until_ready(
        self,
        find: impl Fn() -> Option<Target>,
        time: Duration,
        doze: impl Fn(Duration) -> Result<(), ActError>,
    ) -> Result<(), ActError> {
        let began = Instant::now();
        let left = || time.saturating_sub(began.elapsed());
        let (mut window, mut asked) = (find(), began);
        let (first, mut was) = self.was.clone().unwrap_or_else(|| (window.clone(), None));
        let first = first.map(|window| window.window);
        let own = self.typed.as_ref().zip(window.as_ref()).and_then(|(plan, window)| own_lines(plan, window));
        let own: Vec<Rect> = own.into_iter().chain(self.own).collect();
        let (mut number, mut moves, mut news) = (first, Moves::new(), Others::new());
        // Another window than before the step is there, or came during this wait.
        let (mut is_new, mut has_opened) = (false, false);
        while !left().is_zero() {
            if asked.elapsed() >= ASKS {
                // One that nobody finds just now may still be there.
                (window, asked) = (find().or(window), Instant::now());
            }
            let looked = window.as_ref().and_then(|window| Some((window, look(window, None)?)));
            // Without a picture nobody can tell, and an app that is only starting has no window.
            let Some((window, now)) = looked else {
                doze(left().min(ASKS))?;
                continue;
            };
            if number != Some(window.window) {
                (is_new, has_opened) = (true, is_new || asked > began);
                (number, was, news, moves) = (Some(window.window), None, Others::new(), Moves::new());
            }
            let was = was.get_or_insert_with(|| now.clone());
            let has_bar = matches!(window.kind, Kind::Safari | Kind::Chromium { electron: false, .. });
            let top = if has_bar { now.page_top() } else { i32::MIN };
            news.extend(was.others(&now, Strict::Moving).into_iter().filter(|((_, row), _)| *row >= top));
            moves.see(&now);
            let is_web = window.kind.is_web();
            let rests = match self.opens {
                Some(Opens::App) if !is_new => RESTS,
                Some(Opens::File) if !has_opened && news.is_empty() => OPENS,
                Some(_) => LOADS,
                None if self.typed.is_some() || (self.loads && is_web) => LOADS,
                None => RESTS,
            };
            if let Some(films) = moves.films(rests, began.elapsed() >= BUILDS, top, now.size()) {
                let is_film = |block: &Block| films.iter().any(|film| film.has(*block));
                news.retain(|block, _| !is_film(block));
                let is_ready = is_new || self.opens.is_some() || self.has_news(&news, &own, &now);
                let is_page = |row: i32| !is_web || row >= now.page_top();
                let shown = now.filled().into_keys().filter(|block| is_page(block.1) && !is_film(block)).count();
                let needs_some = is_web || is_new || self.opens.is_some() || !films.is_empty();
                if is_ready && (shown >= SOME || !needs_some) && !self.shows_less(was, &now, &own, is_web) {
                    return Ok(());
                }
            }
            doze(left().min(GLANCES))?;
        }
        Ok(())
    }

    /// Whether something has changed besides the text that the step typed itself.
    fn has_news(&self, news: &Others, own: &[Rect], now: &Scene) -> bool {
        let Some(typed) = &self.typed else { return !news.is_empty() };
        let mut news = news.clone();
        news.retain(|(_, row), _| !own.iter().any(|own| now.blocks(own).1.contains(row)));
        if !own.is_empty() {
            return !news.is_empty();
        }
        // Nobody says where it went, so one change that is no larger than it is taken for it.
        let (lines, letters) = (lines_of(&typed.text), typed.text.chars().count() as f64);
        let size = |film: Film| (film.right - film.left, film.bottom - film.top);
        match &pieces(&news)[..] {
            [] => false,
            [one] => Film::around(one.keys()).map(size).is_some_and(|(across, down)| {
                f64::from(across) > (letters * LETTER).min(LONGEST) / 40.0 + 1.0 || f64::from(down) > lines
            }),
            _ => true,
        }
    }

    /// A list is emptied as soon as something is searched in it, and filled a while after that. So as long as there is less
    /// than before the text was typed, the search may still go on. For a page that was asked for this means nothing.
    fn shows_less(&self, was: &Scene, now: &Scene, own: &[Rect], is_web: bool) -> bool {
        let shown = |scene: &Scene| {
            let lines: Vec<_> = own.iter().map(|own| scene.blocks(own).1).collect();
            scene.filled().into_keys().filter(|(_, row)| !lines.iter().any(|rows| rows.contains(row))).count()
        };
        self.typed.is_some() && !(self.loads && is_web) && shown(now) * 4 < shown(was) * 3
    }
}

/// The lines in which the typed text comes to stand, from one end of the window to the other: the field may show how long
/// it is, or a button that clears it.
fn own_lines(plan: &Plan, window: &Target) -> Option<Rect> {
    let own = line_of(&own_part(plan, window)?, plan);
    Some(Rect { h: own.h + (lines_of(&plan.text) - 1.0) * LINE, ..own })
}

fn lines_of(text: &str) -> f64 {
    text.lines().map(|line| (line.chars().count() as f64 * LETTER / LONGEST).ceil().max(1.0)).sum::<f64>().max(1.0)
}

/// The box around blocks that moved, with its last column and row.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Film {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

impl Film {
    fn around<'a>(blocks: impl Iterator<Item = &'a Block>) -> Option<Film> {
        blocks.map(|(col, row)| Film { left: *col, top: *row, right: *col, bottom: *row }).reduce(|a, b| Film {
            left: a.left.min(b.left),
            top: a.top.min(b.top),
            right: a.right.max(b.right),
            bottom: a.bottom.max(b.bottom),
        })
    }

    fn has(&self, (col, row): Block) -> bool {
        (self.left..=self.right).contains(&col) && (self.top..=self.bottom).contains(&row)
    }

    fn size(&self) -> i32 {
        (self.right - self.left + 1) * (self.bottom - self.top + 1)
    }

    /// The same place, give or take one block.
    fn is_near(&self, other: &Film) -> bool {
        let sides = |film: &Film| [film.left, film.top, film.right, film.bottom];
        sides(self).iter().zip(sides(other)).all(|(a, b)| (a - b).abs() <= 1)
    }
}

/// What has moved in a window since the wait looks at it.
struct Moves {
    began: Instant,
    last: Option<Scene>,
    /// The blocks that looked different from the look before, for as long as it matters.
    seen: VecDeque<(Instant, BTreeSet<Block>)>,
}

impl Moves {
    fn new() -> Moves {
        Moves { began: Instant::now(), last: None, seen: VecDeque::new() }
    }

    fn see(&mut self, now: &Scene) {
        let moved = self.last.as_ref().map(|last| last.moved(now)).unwrap_or_default();
        self.seen.push_back((Instant::now(), moved));
        self.seen.retain(|(when, _)| when.elapsed() <= OPENS);
        self.last = Some(now.clone());
    }

    /// The parts that go on moving where they are, if nothing else has moved for so long. None if something has, or if a part
    /// has come, gone, grown or wandered in that time. In a browser, what turns in its bar says that the page still loads.
    fn films(&self, rests: Duration, may_be: bool, top: i32, size: usize) -> Option<Vec<Film>> {
        if self.began.elapsed() < rests {
            return None;
        }
        let seen: Vec<_> = self.seen.iter().map(|(when, blocks)| (when.elapsed(), blocks)).collect();
        let within = |from: Duration, to: Duration| {
            let seen = seen.iter().filter(move |(ago, _)| *ago < from && *ago >= to);
            seen.flat_map(|(_, blocks)| blocks.iter().copied()).collect::<BTreeSet<Block>>()
        };
        let all: Others = within(rests, Duration::ZERO).into_iter().map(|block| (block, true)).collect();
        if all.is_empty() {
            return Some(Vec::new());
        }
        let halves = [within(rests, rests / 2), within(rests / 2, Duration::ZERO)];
        let films: Vec<Film> = pieces(&all).iter().filter_map(|piece| Film::around(piece.keys())).collect();
        let stays = |film: &Film| {
            let of = |half: &BTreeSet<Block>| Film::around(half.iter().filter(|block| film.has(**block)));
            film.top >= top && halves.iter().all(|half| of(half).is_some_and(|half| half.is_near(film)))
        };
        let is_small = f64::from(films.iter().map(Film::size).sum::<i32>()) <= size as f64 * FILM;
        // A film and an advertisement, but not a page that is filled in many places.
        (may_be && films.len() <= 2 && is_small && films.iter().all(stays)).then_some(films)
    }
}

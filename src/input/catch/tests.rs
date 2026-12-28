//! Games on made-up pictures, through the real loop that looks at the screen. What is pressed goes to the fake desk, and the page
//! goes on from there.

use super::risky;
use crate::capture::rig::{Rig, show};
use crate::changes::tests::{Box4, HALF, Page, SCREEN, next};
use crate::hub::{Frame, Hub, TILES, lock};
use crate::input::driver::{Board, DESKTOP, Desktop, desktop};
use crate::input::guard::tests::board;
use crate::input::tests::{act_as, act_with, acts, served};
use crate::input::{ActError, Asker, BAR_SESSION, By, Care, How, Input, Of, Outcome, STOPPED, Task, parse_items};
use crate::quiet::desk::Part;
use crate::quiet::lookout::{Lies, Lookout};
use crate::quiet::{Facts, Kind, Point, Rect};
use crate::settings::Store;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, sleep};
use std::time::{Duration, Instant};

const PAGE: Kind = Kind::Chromium { takes_clicks: true, electron: false };
const EYE: &str = "eye-1";
/// Where the targets are, in points, and the same in the pixels of the picture that the AI has.
const FIELD: Box4 = (300, 200, 1200, 600);
const GROUND: [u8; 3] = [43, 135, 209];
const WHITE: [u8; 3] = [250; 3];

/// What the page shows from some time on, in milliseconds since the pictures began.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Shape {
    Target(f64),
    Box((i32, i32), [u8; 3]),
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Shown {
    at: Point,
    shape: Shape,
    from: u32,
    until: u32,
}

impl Shown {
    fn target(at: Point, from: u32) -> Shown {
        Shown { at, shape: Shape::Target(50.0), from, until: u32::MAX }
    }

    fn of(at: Point, size: (i32, i32), from: u32) -> Shown {
        Shown { at, shape: Shape::Box(size, WHITE), from, until: u32::MAX }
    }

    fn frame(&self) -> Rect {
        let (w, h) = match self.shape {
            Shape::Target(radius) => (2.0 * radius, 2.0 * radius),
            Shape::Box((w, h), _) => (w.into(), h.into()),
        };
        Rect { x: self.at.0 - w / 2.0, y: self.at.1 - h / 2.0, w, h }
    }
}

/// The page, and what happens there when it is pressed.
#[derive(Default)]
struct Game {
    shown: Vec<Shown>,
    /// So long something takes to fade in.
    fade: u32,
    /// Beside the field a film plays.
    film: bool,
    seed: u64,
    /// So many of what the desk got have been looked at.
    read: usize,
    pressed: Vec<(Point, Instant)>,
    /// From when on the newest thing was to be seen in a picture.
    painted: Option<Instant>,
    /// Milliseconds from that picture to the press.
    took: Vec<f64>,
    plays: Option<Plays>,
}

type Plays = Box<dyn FnMut(&mut Game, Point, u32) + Send>;

struct Field {
    hub: Arc<Hub>,
    input: Arc<Input>,
    owner: Arc<Store>,
    game: Arc<Mutex<Game>>,
    rig: Rig,
    _turn: MutexGuard<'static, ()>,
}

impl Drop for Field {
    fn drop(&mut self) {
        // Whoever has asked a slow page about a place is not to find the desk of the next test.
        if change(|now| std::mem::take(&mut now.slow)) > Duration::ZERO {
            sleep(Duration::from_millis(100));
        }
        self.input.end();
    }
}

fn change<T>(f: impl FnOnce(&mut Desktop) -> T) -> T {
    f(&mut lock(&DESKTOP))
}

fn part(pid: u32, role: &str, label: &str, frame: Rect, inside: usize) -> Part {
    let facts = Facts { role: role.into(), label: label.into(), enabled: true, frame, ..Facts::default() };
    Part { pid, inside, facts, ..Part::default() }
}

/// The AI has had a picture of the screen.
fn looked_at(hub: &Hub) {
    let (seq, tiles) = (1, Arc::from(vec![0u64; TILES]));
    hub.publish(Frame { seq, width: 1280, height: 720, rgba: Vec::new(), tiles, screen: SCREEN });
}

fn whole() -> Rect {
    Rect { x: 0.0, y: 0.0, w: 1920.0, h: 1080.0 }
}

/// The owner works in Mail, which lies on another screen, and the game is in the window of a browser.
fn field(kind: Kind, game: Game, plays: impl FnMut(&mut Game, Point, u32) + Send + 'static) -> Field {
    let _turn = desktop(&[("Mail", 3000..4000), ("Games", 0..1920)]);
    let mail = Rect { x: 3000.0, y: 0.0, w: 1000.0, h: 1000.0 };
    let window = Part { kind: Some(kind), ..part(2, "AXWindow", "Practice", whole(), 0) };
    change(|now| {
        now.parts = vec![Part::default(), part(1, "AXWindow", "Inbox", mail, 0), window];
        if kind.is_web() {
            now.parts.push(part(2, "AXWebArea", "", whole(), 2));
        }
    });
    let hub = Hub::new();
    looked_at(&hub);
    let owner = Store::open(std::env::temp_dir().join("eyeline-no-such-settings.json")).unwrap();
    let input = Arc::new(Input::start(true, owner.clone()).ok().unwrap());
    let game = Arc::new(Mutex::new(game));
    lock(&game).plays = Some(Box::new(plays));
    let (now, painted) = (game.clone(), game.clone());
    let shows = move |ms: u32| {
        let mut game = lock(&now);
        while let Some(at) = game.next_press() {
            let when = Instant::now();
            game.pressed.push((at, when));
            if let Some(painted) = game.painted.take() {
                game.took.push(when.duration_since(painted).as_secs_f64() * 1e3);
            }
            let mut plays = game.plays.take().expect("put back below");
            plays(&mut game, at, ms);
            game.plays = Some(plays);
        }
        let there = |one: &&Shown| (one.from..one.until).contains(&ms);
        let bright = |one: &Shown| ((ms - one.from) * 10).checked_div(game.fade).unwrap_or(10).min(10);
        let all: Vec<_> = game.shown.iter().filter(there).map(|one| (one.at, one.shape, bright(one))).collect();
        (all, if game.film { ms / 40 } else { 0 })
    };
    let ground = Page::plain(GROUND);
    let paint = move |(all, film): &(Vec<(Point, Shape, u32)>, u32), raw: &mut Vec<u8>| {
        let mut page = ground.clone();
        if *film > 0 {
            page.film((1560, 200, 300, 600), *film);
        }
        for (at, shape, bright) in all {
            let there = f64::from(*bright) / 10.0;
            match shape {
                Shape::Target(radius) => page.target(*at, *radius, there),
                Shape::Box((w, h), color) => {
                    let color = crate::changes::tests::mix(GROUND, *color, there);
                    page.put((at.0 as i32 - w / 2, at.1 as i32 - h / 2, *w, *h), color);
                }
            }
        }
        *raw = page.raw;
        if all.iter().any(|(.., bright)| *bright > 0) {
            lock(&painted).painted.get_or_insert_with(Instant::now);
        }
    };
    let rig = show((&hub, &owner), (HALF, SCREEN), shows, paint);
    Field { hub, input, owner, game, rig, _turn }
}

impl Game {
    fn next_press(&mut self) -> Option<Point> {
        let now = lock(&DESKTOP);
        while let Some(got) = now.got.get(self.read) {
            self.read += 1;
            let is_press = got.starts_with("Games got") && got.contains("eft ") && !got.contains("release");
            if is_press {
                let at =
                    got.split(" at ").nth(1).map(|at| at.split(' ').map(|p| p.parse().unwrap()).collect::<Vec<_>>());
                return Some(at.map_or((now.cursor.0.into(), now.cursor.1.into()), |at| (at[0], at[1])));
            }
        }
        None
    }

    fn somewhere(&mut self) -> Point {
        let (x, y, w, h) = FIELD;
        // Zero never becomes anything else.
        self.seed = self.seed.max(77);
        let mut within =
            |from: i32, long: i32| f64::from(from + 60 + (next(&mut self.seed) % (long as u64 - 120)) as i32);
        (within(x, w), within(y, h))
    }
}

/// The one that was hit goes, and the next one comes a moment later.
fn jumps(game: &mut Game, at: Point, ms: u32) {
    let is_hit = |one: &Shown| one.frame().has(at) && one.from <= ms;
    if let Some(which) = game.shown.iter().position(is_hit) {
        let old = game.shown.remove(which);
        let mut to = game.somewhere();
        while (to.0 - old.at.0).hypot(to.1 - old.at.1) < 130.0 {
            to = game.somewhere();
        }
        game.shown.insert(0, Shown { at: to, from: ms + 20, ..old });
        game.painted = None;
    }
}

const START: Point = (900.0, 500.0);

/// A game with one target that jumps when it is hit.
fn one_target() -> Game {
    Game { shown: vec![Shown::target(START, 0)], ..Game::default() }
}

fn pixels((x, y): Point) -> (f64, f64) {
    (x / 1.5, y / 1.5)
}

fn click(at: Point) -> Value {
    let (x, y) = pixels(at);
    json!({"type": "click", "x": x, "y": y})
}

fn catch(times: u32, within: f64) -> Value {
    let (x, y, w, h) = FIELD;
    let area: Vec<f64> = [x, y, w, h].map(|side| f64::from(side) / 1.5).into();
    json!({"type": "click", "area": area, "times": times, "within": within})
}

/// The AI of an eye, for as long as it waits for the answer.
fn asker(waits: Arc<dyn Fn() -> bool + Send + Sync>) -> Asker {
    Asker { session: EYE.into(), task: Task::default(), waits, since: 0, care: Care::default() }
}

impl Field {
    fn act(&self, steps: Value) -> Result<Vec<Outcome>, ActError> {
        act_as(EYE, &self.input, &self.hub, steps)
    }

    /// The steps go on elsewhere. Gives how they end, and when.
    fn begin(&self, steps: Value) -> thread::JoinHandle<(Result<Vec<Outcome>, ActError>, Instant)> {
        let (hub, input) = (self.hub.clone(), self.input.clone());
        thread::spawn(move || (act_as(EYE, &input, &hub, steps), Instant::now()))
    }

    fn ms(&self) -> u32 {
        self.rig.began.elapsed().as_millis() as u32
    }

    fn game<T>(&self, f: impl FnOnce(&mut Game) -> T) -> T {
        f(&mut lock(&self.game))
    }

    fn presses(&self) -> usize {
        // The page learns of a press with its next picture, and gives one only as long as somebody wants it.
        let _watch = self.hub.watch();
        sleep(Duration::from_millis(30));
        self.game(|game| game.pressed.len())
    }

    fn until_pressed(&self, many: usize) {
        let began = Instant::now();
        while self.game(|game| game.pressed.len()) < many {
            assert!(began.elapsed() < Duration::from_secs(8), "it never came to that");
            sleep(Duration::from_millis(1));
        }
    }

    /// The step ends with an error that says this, and nothing was pressed after so many.
    fn ends(&self, steps: Value, says: &str, presses: usize) -> ActError {
        let stop = self.act(steps).unwrap_err();
        assert!(stop.message.contains(says), "{}", stop.message);
        assert_eq!((stop.status, stop.look, self.presses()), (409, true, presses), "{}", stop.message);
        stop
    }
}

fn says(did: &Result<Vec<Outcome>, ActError>) -> String {
    let did = did.as_ref().unwrap_or_else(|e| panic!("{}", e.message));
    did.last().and_then(|last| last.says.clone()).unwrap_or_default()
}

fn spread(mut all: Vec<f64>) -> (f64, f64, f64) {
    all.sort_by(f64::total_cmp);
    (all[0], all[all.len() / 2], all[all.len() - 1])
}

#[test]
fn thirty_targets_that_jump_are_one_request() {
    for (fade, film) in [(0, false), (0, true), (100, false)] {
        let field = field(PAGE, Game { fade, film, ..one_target() }, jumps);
        let began = Instant::now();
        let did = field.act(json!([click(START), catch(29, 30.0)]));
        let (said, all) = (says(&did), began.elapsed());
        let (pressed, took) = (field.presses(), field.game(|game| std::mem::take(&mut game.took)));
        println!("fade {fade} ms, film beside it {film}: {said} The whole request took {all:.1?}.");
        let (first, others) = (took[took.len() - 29], took[took.len() - 28..].to_vec());
        let (least, middle, most) = spread(others);
        println!(
            "  from the first picture to the press {least:.1}, {middle:.1}, {most:.1} ms; the first one {first:.0}"
        );
        assert_eq!((pressed, did.as_ref().unwrap().len()), (30, 2));
        assert!(field.game(|game| game.shown[0].at != game.pressed[29].0), "each one was hit");
        assert!(
            said.starts_with("29 pressed in ") && said.contains("; then that is as many as you asked for."),
            "{said}"
        );
        let last = field.game(|game| pixels(game.pressed[29].0));
        assert!(said.ends_with(&format!("The last one was at {:.0}, {:.0}.", last.0, last.1)), "{said}, {last:?}");
        assert_eq!(did.unwrap()[1].result, How::Done);
        assert!(cfg!(debug_assertions) || fade > 0 || middle < 20.0, "{middle}");
        assert!(all < Duration::from_secs(10), "{all:?}");
    }
}

#[test]
fn a_native_window_says_at_once_what_lies_there_so_its_first_one_is_quick_too() {
    let field = field(Kind::Native, one_target(), jumps);
    // Without a control there only the real mouse can press it.
    field.act(json!([click(START), catch(3, 3.0)])).unwrap();
    assert_eq!(field.presses(), 4);
    let took = field.game(|game| game.took[1]);
    println!("the first one in a window of its own: {took:.0} ms");
    assert!(
        cfg!(debug_assertions) || took < 350.0,
        "whether something moves all the time is known after 300 ms: {took}"
    );
}

#[test]
fn it_is_over_when_nothing_new_comes_and_the_rest_of_the_time_is_not_waited_for() {
    let game = Game { shown: vec![Shown::target(START, 0)], ..Game::default() };
    let field =
        field(PAGE, game, |game, at, ms| if game.pressed.len() < 4 { jumps(game, at, ms) } else { game.shown.clear() });
    let began = Instant::now();
    let key = json!({"type": "key", "key": "a", "app": "Games"});
    field.input.record().begin(Some("play it".into()), None);
    let did = field.act(json!([click(START), catch(30, 30.0), key])).unwrap();
    let said = did[1].says.clone().unwrap();
    assert!(said.starts_with("3 pressed in ") && said.contains("; then nothing new came for 3 s."), "{said}");
    assert!(began.elapsed() < Duration::from_secs(6), "{:?}", began.elapsed());
    assert_eq!(did[1].result, How::Sent, "it was asked for more, so nothing shows that this was all");
    // Nobody can do that again by heart.
    assert!(field.input.record().take("play it").is_none());
    // The next step follows.
    assert!(did.len() == 3 && change(|now| now.got.last().unwrap().contains("posted a")));
}

#[test]
fn what_was_there_before_is_not_new_and_without_a_press_it_is_not_done() {
    let field = field(PAGE, one_target(), jumps);
    let began = Instant::now();
    let stop =
        field.ends(json!([catch(30, 1.0)]), "Nothing was pressed: nothing new came in 1 s, or it was greyed out.", 0);
    assert!(stop.did.is_empty() && (1.0..2.0).contains(&began.elapsed().as_secs_f64()), "{:?}", began.elapsed());
    // A picture that shows it is all it takes, also long after the last one.
    let comes = field.ms() + 1200;
    field.game(|game| game.shown = vec![Shown::of(START, (160, 60), comes)]);
    let said = says(&field.act(catch(1, 5.0)));
    assert!(said.starts_with("1 pressed in 1.") && !said.contains("each"), "{said}");
    assert_eq!(field.presses(), 1);
}

#[test]
fn it_ends_when_a_dialog_opens_and_presses_nothing_in_it() {
    // It holds a button whose name says nothing bad, and the page tells of it at once.
    let field = field(PAGE, one_target(), |game, at, ms| {
        if game.pressed.len() < 4 {
            return jumps(game, at, ms);
        }
        game.shown = vec![Shown::of((900.0, 500.0), (800, 440), ms + 20)];
        let button = Rect { x: 850.0, y: 480.0, w: 100.0, h: 40.0 };
        change(|now| now.parts.push(part(2, "AXButton", "Next round", button, 3)));
    });
    let stop = field.ends(json!([click(START), catch(30, 10.0)]), "a large part of the area changed at once", 4);
    assert!(stop.message.starts_with("STOPPED: 3 pressed in ") && stop.did.len() == 1, "{}", stop.message);
}

/// After three targets this comes instead of the next one, and the page tells of it so many milliseconds later.
fn then_comes(field: &Field, size: (i32, i32), tells: Vec<Part>, after: u64) {
    let tells = Mutex::new(Some(tells));
    let game = field.game.clone();
    let comes = move |now: &mut Game, at: Point, ms: u32| {
        if now.pressed.len() < 4 {
            return jumps(now, at, ms);
        }
        now.shown = vec![Shown::of((900.0, 500.0), size, ms + 20)];
        let Some(tells) = lock(&tells).take() else { return };
        if after == 0 {
            return change(|now| now.parts.extend(tells));
        }
        thread::spawn(move || {
            sleep(Duration::from_millis(20 + after));
            change(|now| now.parts.extend(tells));
        });
    };
    lock(&game).plays = Some(Box::new(comes));
}

fn named(role: &str, label: &str, (w, h): (i32, i32), inside: usize) -> Part {
    let (w, h) = (f64::from(w), f64::from(h));
    part(2, role, label, Rect { x: 900.0 - w / 2.0, y: 500.0 - h / 2.0, w, h }, inside)
}

/// What a page takes for a group says nothing, and neither does the one around it.
fn wrapped(times: usize, size: (i32, i32)) -> Vec<Part> {
    // The first new one is number 4, and the page itself number 3.
    (0..times).map(|i| named("AXGroup", "", size, 3 + i)).collect()
}

#[test]
fn what_sends_buys_or_deletes_is_never_pressed_however_it_is_built() {
    const BIG: (i32, i32) = (190, 60);
    const LIKE: (i32, i32) = (100, 100);
    let words = |label: &str, inside| named("AXStaticText", label, (90, 30), inside);
    let deep = |outer: Part| {
        [
            vec![outer],
            wrapped(7, BIG).into_iter().map(|one| Part { inside: one.inside + 1, ..one }).collect(),
            vec![words("Now", 11)],
        ]
        .concat()
    };
    let field_of = |kind| field(kind, one_target(), jumps);
    type Case = (&'static str, (i32, i32), Vec<Part>, u64);
    let cases: Vec<Case> = vec![
        ("a button \"Delete\"", BIG, vec![named("AXButton", "Delete", BIG, 3)], 0),
        // As large as the targets, and on a page that tells of it at once.
        ("a button \"Buy now\"", LIKE, vec![named("AXButton", "Buy now", LIKE, 3)], 0),
        // The page is drawn first and told later.
        ("a button \"Accept all\"", BIG, vec![named("AXButton", "Accept all", BIG, 3)], 100),
        ("a link \"4,99 €\"", BIG, vec![named("AXLink", "4,99 €", BIG, 3)], 0),
        // Words that nobody has called a button.
        ("the words \"Delete everything\"", BIG, vec![words("Delete everything", 3)], 0),
        // Harmless words, and the name stands far above them.
        ("the words \"Pay the bill\"", BIG, deep(named("AXGroup", "Pay the bill", BIG, 3)), 0),
        // The place that would be pressed says nothing, and the words lie beside it.
        (
            "the words \"Send\"",
            BIG,
            vec![
                named("AXGroup", "", BIG, 3),
                Part {
                    facts: Facts { frame: Rect { x: 910.0, y: 510.0, w: 60.0, h: 15.0 }, ..words("Send", 4).facts },
                    ..words("Send", 4)
                },
            ],
            0,
        ),
    ];
    for (what, size, tells, after) in cases {
        let field = field_of(PAGE);
        then_comes(&field, size, tells, after);
        let stop = field.ends(
            json!([click(START), catch(30, 10.0)]),
            &format!("then {what} came, which is not pressed unasked"),
            4,
        );
        assert!(stop.message.starts_with("STOPPED: 3 pressed in ") && stop.did.len() == 1, "{}", stop.message);
    }
    // The first thing that comes is no other than the rest.
    let field = field_of(PAGE);
    field.game(|game| game.shown = vec![Shown::of((900.0, 500.0), BIG, field.ms() + 700)]);
    change(|now| now.parts.push(named("AXButton", "Unsubscribe", BIG, 3)));
    field.ends(catch(1, 5.0), "Nothing was pressed: a button \"Unsubscribe\" came", 0);
}

#[test]
fn a_native_window_that_does_not_answer_gets_no_press_and_a_page_does() {
    for (kind, inside, presses) in [(Kind::Native, 2, 0), (PAGE, 3, 1)] {
        let field = field(kind, one_target(), jumps);
        field.game(|game| game.shown = vec![Shown::of((900.0, 500.0), (190, 60), field.ms() + 600)]);
        change(|now| now.parts.push(Part { gone: true, ..named("AXButton", "Delete", (190, 60), inside) }));
        match kind {
            Kind::Native => drop(field.ends(catch(1, 5.0), "the app does not say what it is", 0)),
            _ => assert!(says(&field.act(catch(1, 5.0))).starts_with("1 pressed")),
        }
        assert_eq!(field.presses(), presses);
    }
    // One that draws everything itself is not even begun with.
    let field = field(Kind::Canvas, one_target(), jumps);
    let stop = field.act(json!([click(START), catch(3, 5.0)])).unwrap_err();
    assert!(stop.message.contains("does not say what lies in its window") && field.presses() == 0, "{}", stop.message);
}

#[test]
fn after_drawings_a_button_ends_it_and_words_are_left_alone() {
    // The end of a game: a line of text, and then a button that says nothing bad.
    let field = field(PAGE, one_target(), jumps);
    then_comes(&field, (190, 60), vec![named("AXButton", "Try again", (190, 60), 3)], 100);
    let stop =
        field.ends(json!([click(START), catch(30, 10.0)]), "a button \"Try again\" came, which is something else", 4);
    assert!(stop.message.contains("3 pressed in "), "{}", stop.message);
    drop(field);
    let field = self::field(PAGE, one_target(), jumps);
    then_comes(&field, (190, 60), vec![named("AXStaticText", "Your time: 412 ms", (190, 60), 3)], 100);
    let said = says(&field.act(json!([click(START), catch(30, 10.0)])));
    assert!(said.starts_with("3 pressed in ") && said.contains("nothing new came for 3 s"), "{said}");
    assert_eq!(field.presses(), 4);
}

#[test]
fn a_counter_beside_the_targets_is_not_counted() {
    // It is drawn, so nothing says what it is, and it changes together with every new target.
    let counts = |game: &mut Game, at: Point, ms: u32| {
        jumps(game, at, ms);
        game.shown.truncate(1);
        // Long enough for the counter to stand there alone before the next two come.
        let from = ms + 300;
        game.shown[0].from = from;
        let shade = if game.pressed.len().is_multiple_of(2) { [250, 220, 60] } else { [60, 20, 20] };
        game.shown.push(Shown { shape: Shape::Box((40, 40), shade), ..Shown::of((330.0, 230.0), (40, 40), from) });
    };
    let field = field(PAGE, one_target(), counts);
    let said = says(&field.act(json!([click(START), catch(12, 20.0)])));
    println!("{said}");
    let on_it = field.game(|game| game.pressed.iter().filter(|(at, _)| at.0 < 360.0 && at.1 < 260.0).count());
    assert!(on_it <= 1, "only before any target is known: {on_it}");
    assert_eq!(field.presses(), 13);
}

#[test]
fn cards_that_light_up_are_pressed_also_two_at_once() {
    let cards: Vec<Point> =
        (0..6).map(|i| (500.0 + f64::from(i % 3) * 300.0, 350.0 + f64::from(i / 3) * 250.0)).collect();
    let lit = cards.clone();
    let field = field(PAGE, Game::default(), move |game, at, ms| {
        game.shown.retain(|one| !one.frame().has(at));
        if game.shown.is_empty() && game.pressed.len() < 6 {
            let next = game.pressed.len();
            game.shown = lit[next..next + 2].iter().map(|at| Shown::of(*at, (110, 110), ms + 60)).collect();
        }
    });
    for (i, at) in cards.iter().enumerate() {
        let frame = Rect { x: at.0 - 55.0, y: at.1 - 55.0, w: 110.0, h: 110.0 };
        change(|now| now.parts.push(part(2, "AXButton", &format!("Card {}", i + 1), frame, 3)));
    }
    let from = field.ms() + 700;
    field.game(|game| game.shown = cards[..2].iter().map(|at| Shown::of(*at, (110, 110), from)).collect());
    let said = says(&field.act(catch(6, 15.0)));
    assert!(said.starts_with("6 pressed in ") && field.presses() == 6, "{said}");
    let mut hit: Vec<_> = field.game(|game| {
        game.pressed
            .iter()
            .map(|(at, _)| cards.iter().position(|card| (card.0 - at.0).abs() < 55.0 && (card.1 - at.1).abs() < 55.0))
            .collect()
    });
    hit.sort_unstable();
    assert_eq!(hit, (0..6).map(Some).collect::<Vec<_>>());
}

#[test]
fn a_stop_in_the_middle_ends_it_before_the_next_press() {
    for how in ["stop", "pause", "switch", "gone"] {
        let file = crate::settings::tests::temp(&format!("catch-{how}"));
        let mut field = field(PAGE, one_target(), jumps);
        field.owner = Store::open(file.clone()).unwrap();
        field.input = Arc::new(Input::start(true, field.owner.clone()).ok().unwrap());
        let waits = Arc::new(AtomicBool::new(true));
        let play = thread::spawn({
            let (hub, input, waits) = (field.hub.clone(), field.input.clone(), waits.clone());
            let waits = move || waits.load(SeqCst);
            let asker = asker(Arc::new(waits));
            let steps = parse_items(&json!([click(START), catch(60, 20.0), click(START)])).unwrap();
            move || (input.act(&hub, steps, asker), Instant::now())
        });
        field.until_pressed(6);
        let since = Instant::now();
        match how {
            "stop" => field.input.halt(Some("")),
            "pause" => drop(field.owner.update(|s| s.paused = true)),
            "switch" => field.input.allow(false).unwrap(),
            _ => waits.store(false, SeqCst),
        }
        sleep(Duration::from_millis(60));
        let pressed = field.presses();
        let (told, at) = play.join().unwrap();
        let told = told.unwrap_err();
        let because = match how {
            "stop" => STOPPED,
            "pause" => "paused",
            "switch" => "has not let AIs use",
            _ => "hung up",
        };
        assert!(told.message.contains(because) && told.did.len() == 1, "{how}: {}", told.message);
        assert!(at - since < Duration::from_millis(100), "{how}: {:?}", at - since);
        sleep(Duration::from_millis(200));
        assert_eq!(field.presses(), pressed, "{how}: it went on");
        assert!(field.hub.demanded_fps().is_none(), "nobody watches any more");
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }
}

#[test]
fn what_they_order_themselves_goes_in_between_and_a_second_act_of_the_same_ai_does_not() {
    let field = field(PAGE, one_target(), jumps);
    let play = field.begin(json!([click(START), catch(60, 20.0)]));
    field.until_pressed(5);
    let key = json!({"type": "key", "key": "a", "app": "Mail"});
    let mut waited = Vec::new();
    for _ in 0..10 {
        let asked = Instant::now();
        act_as(BAR_SESSION, &field.input, &field.hub, key.clone()).unwrap();
        waited.push(asked.elapsed().as_secs_f64() * 1e3);
        sleep(Duration::from_millis(30));
    }
    println!("their own order took, in ms: {:.1?}", spread(waited.clone()));
    assert!(spread(waited).2 < 100.0);
    let refused = field.act(key).unwrap_err();
    assert!(refused.message.starts_with("busy"), "{}", refused.message);
    let said = says(&play.join().unwrap().0);
    assert!(said.starts_with("60 pressed in "), "{said}");
    assert_eq!(field.presses(), 61);
}

#[test]
fn a_word_to_the_eye_ends_it_and_so_do_their_hands_in_that_window() {
    let field = field(PAGE, one_target(), jumps);
    // They type in Mail all the time, which is no reason to stop.
    change(|now| now.owner_busy = true);
    let play = field.begin(json!([click(START), catch(60, 20.0)]));
    field.until_pressed(8);
    field.hub.changes.hears_them();
    let (told, _) = play.join().unwrap();
    let told = told.unwrap_err();
    assert!(told.look && told.message.contains("; then the user began to speak."), "{}", told.message);
    // Another program has nothing to do with what they say to the eye. The next target is there already.
    sleep(Duration::from_millis(80));
    let other = act_with("claude", Care::default(), &field.input, &field.hub, catch(1, 1.0)).unwrap_err();
    assert!(other.message.contains("nothing new came in 1 s"), "{}", other.message);
    sleep(Duration::from_millis(1100));
    let at = field.game(|game| game.shown[0].at);
    let (play, pressed) = (field.begin(json!([click(at), catch(60, 20.0)])), field.presses());
    field.until_pressed(pressed + 4);
    let since = Instant::now();
    // They click into it, which brings it forward.
    change(|now| (now.keyboard, now.pressed[1]) = (Some(2), now.pressed[1] + 1));
    let (told, at) = play.join().unwrap();
    let told = told.unwrap_err();
    assert!(told.look && told.message.contains("the user used the mouse or keyboard there"), "{}", told.message);
    assert!(at - since < Duration::from_millis(200), "{:?}", at - since);
}

#[test]
fn it_ends_when_the_page_changes_the_window_moves_or_something_lies_over_it() {
    type Change = fn(&mut Desktop);
    let cases: [(&str, Change); 5] = [
        ("the window showed another page, \"Results\"", |now| now.parts[2].facts.label = "Results".into()),
        ("the window closed or moved", |now| now.parts[2].facts.frame.x = 40.0),
        ("Mail lay over it", |now| now.apps[0].1 = 0..1920),
        // Another window of the same browser.
        ("another one opened over it", |now| now.parts[1] = part(2, "AXWindow", "Pop-up", whole(), 0)),
        // Only the number in the title is another one.
        ("that is as many as you asked for", |now| now.parts[2].facts.label = "Practice 2".into()),
    ];
    for (what, happens) in cases {
        let field = field(PAGE, one_target(), jumps);
        let play = field.begin(json!([click(START), catch(20, 20.0)]));
        field.until_pressed(5);
        change(happens);
        let since = Instant::now();
        let (told, at) = play.join().unwrap();
        let told = told.map_or_else(|e| e.message, |did| did[1].says.clone().unwrap());
        assert!(told.contains(what), "{what}: {told}");
        println!("{what}: {:.0?}", at - since);
        assert!(at - since < Duration::from_millis(if what.starts_with("that") { 5000 } else { 400 }), "{told}");
    }
}

#[test]
fn nobody_begins_where_nothing_can_be_seen() {
    let steps = json!([click(START), catch(3, 5.0)]);
    let named =
        || json!([{"type": "click", "x": 1, "y": 1}, {"type": "click", "area": [200, 200, 400, 300], "app": "Games"}]);
    let field = field(PAGE, one_target(), jumps);
    change(|now| now.apps[0].1 = 0..1920);
    let stop = field.ends(named(), "Mail lies over it", 0);
    assert!(stop.message.contains("open_app with front brings Games forward"), "{}", stop.message);
    drop(field);
    // The system gives no picture, so the game is not even begun.
    let field = self::field(PAGE, one_target(), jumps);
    let hub = Hub::new();
    looked_at(&hub);
    hub.set_capture_error(Some("Screen Recording permission is missing.".into()));
    let stop = act_as(EYE, &field.input, &hub, steps.clone()).unwrap_err();
    assert_eq!((stop.status, field.presses()), (503, 0));
    assert!(stop.message.ends_with("nobody can see what comes on the screen: Screen Recording permission is missing"));
}

#[test]
fn where_only_the_real_mouse_can_press_it_is_put_back_at_the_end_and_their_hands_end_it() {
    let play = |field: &Field| {
        change(|now| (now.like_windows, now.cursor) = (true, (3333, 444)));
        field.begin(json!([click(START), catch(12, 20.0)]))
    };
    let field = field(Kind::Native, one_target(), jumps);
    let done = play(&field);
    // Their own order in between gets its keys to Mail, and the game goes on.
    field.until_pressed(4);
    act_as(BAR_SESSION, &field.input, &field.hub, json!({"type": "key", "key": "a", "app": "Mail"})).unwrap();
    let (told, _) = done.join().unwrap();
    assert!(says(&told).starts_with("12 pressed in "), "{}", says(&told));
    assert_eq!(told.unwrap()[1].by, By::Mouse);
    let took = field.game(|game| game.took[2..].to_vec());
    println!("with the real mouse from the picture to the press {:.1?} ms", spread(took));
    sleep(Duration::from_millis(200));
    // The pointer and the app in front are theirs again.
    assert_eq!(change(|now| (now.cursor, now.keyboard)), ((3333, 444), Some(1)));
    drop(field);
    let field = self::field(Kind::Native, one_target(), jumps);
    let done = play(&field);
    field.until_pressed(5);
    change(|now| (now.owner_busy, now.cursor) = (true, (20, 20)));
    let (told, _) = done.join().unwrap();
    let told = told.unwrap_err();
    assert!(told.look && told.message.contains("the user used the mouse or keyboard there"), "{}", told.message);
    sleep(Duration::from_millis(200));
    assert_eq!(change(|now| now.cursor), (20, 20), "they have it now");
}

#[test]
fn an_area_that_means_nothing_is_refused_with_a_word_on_how_to_put_it_right() {
    let field = field(PAGE, one_target(), jumps);
    let with = |more: Value| {
        let mut step = catch(3, 5.0);
        more.as_object().unwrap().iter().for_each(|(name, value)| step[name] = value.clone());
        step
    };
    let refused = |step: Value| {
        let parsed = parse_items(&step);
        let refused = parsed.map_or_else(Err, |items| field.input.act(&field.hub, items, asker(Arc::new(|| true))));
        let e = refused.unwrap_err();
        assert_eq!(e.status, 400, "{step}: {}", e.message);
        e.message
    };
    for bad in [json!([1, 2, 3]), json!("all"), json!([0, 0, 0, 50]), json!([10, 10, 50, -5]), json!([1, 2, 3, "x"])] {
        assert!(refused(with(json!({"area": bad}))).contains("area is [x, y, width, height] in pixels"));
    }
    // Corners instead of a size.
    assert!(refused(with(json!({"area": [400, 200, 1000, 700]}))).contains("beyond the 1280x720 picture"));
    for bad in [json!(0), json!(61), json!(2.5), json!(-1)] {
        assert!(refused(with(json!({"times": bad}))).contains("times is a whole number from 1 to 60"));
    }
    for bad in [json!(0), json!(31), json!(-2)] {
        assert!(refused(with(json!({"within": bad}))).contains("at most 30 seconds"));
    }
    for more in
        [json!({"x": 1, "y": 2}), json!({"count": 2}), json!({"button": "right"}), json!({"type": "scroll", "dy": 1})]
    {
        assert!(refused(with(more)).contains("area goes with a plain click alone"));
    }
    for more in [json!({"name": "Skip"}), json!({"element": 3}), json!({"modifiers": ["shift"]})] {
        assert!(refused(with(more)).contains("area stands alone"));
    }
    assert!(refused(json!({"type": "click", "x": 1, "y": 1, "times": 2})).contains("for a double click give count"));
    assert!(refused(json!([catch(3, 20.0), catch(3, 15.0)])).contains("add up to at most 30 seconds"));
    assert_eq!(field.presses(), 0);
}

#[test]
fn a_page_that_is_slow_to_answer_holds_no_press_up_and_what_it_says_late_still_ends_it() {
    let field = field(PAGE, one_target(), jumps);
    // Two questions for each place, so 60 ms.
    change(|now| now.slow = Duration::from_millis(30));
    let said = says(&field.act(json!([click(START), catch(12, 20.0)])));
    assert!(said.starts_with("12 pressed in ") && field.presses() == 13, "{said}");
    let took = field.game(|game| game.took[2..].to_vec());
    println!("in a slow page from the picture to the press {:.1?} ms", spread(took.clone()));
    assert!(cfg!(debug_assertions) || spread(took).1 < 20.0);
    drop(field);
    // It looks just like a target, and the answer takes too long.
    let field = self::field(PAGE, one_target(), jumps);
    change(|now| now.slow = Duration::from_millis(30));
    then_comes(&field, (100, 100), vec![named("AXButton", "Buy now", (100, 100), 3)], 0);
    let stop = field.act(json!([click(START), catch(30, 10.0)])).unwrap_err();
    println!("{}", stop.message);
    assert!(stop.look && stop.message.contains("a button \"Buy now\""), "{}", stop.message);
}

#[test]
fn what_is_greyed_out_is_pressed_as_soon_as_it_can_be() {
    let field = field(PAGE, Game::default(), jumps);
    let from = field.ms() + 600;
    field.game(|game| game.shown = vec![Shown::of((900.0, 500.0), (190, 60), from)]);
    let skip = named("AXButton", "Skip", (190, 60), 3);
    change(|now| now.parts.push(Part { facts: Facts { enabled: false, ..skip.facts.clone() }, ..skip }));
    let play = field.begin(catch(1, 8.0));
    sleep(Duration::from_millis(1300));
    assert_eq!(field.presses(), 0);
    let since = Instant::now();
    change(|now| now.parts[4].facts.enabled = true);
    let (told, at) = play.join().unwrap();
    assert!(says(&told).starts_with("1 pressed") && at - since < Duration::from_millis(100), "{:?}", at - since);
    // One that stays so is not waited for any longer than all the rest.
    let from = field.ms() + 300;
    field.game(|game| game.shown = vec![Shown::of((900.0, 500.0), (190, 60), from)]);
    change(|now| now.parts[4].facts.enabled = false);
    let began = Instant::now();
    field.ends(catch(1, 1.0), "nothing new came in 1 s, or it was greyed out", 1);
    assert!(began.elapsed() < Duration::from_millis(1500), "{:?}", began.elapsed());
}

#[test]
fn a_button_that_is_drawn_over_a_film_is_pressed() {
    let field = field(PAGE, Game { film: true, ..Game::default() }, jumps);
    let from = field.ms() + 1500;
    // The film plays at the right, from 1560 to 1860.
    field.game(|game| game.shown = vec![Shown::of((1750.0, 740.0), (160, 60), from)]);
    let step = json!({"type": "click", "area": [1040.0, 440.0, 200.0, 100.0], "within": 6});
    let said = says(&field.act(step));
    let on_it =
        |field: &Field| field.game(|game| Shown::of((1750.0, 740.0), (160, 60), 0).frame().has(game.pressed[0].0));
    assert!(said.starts_with("1 pressed in ") && field.presses() == 1 && on_it(&field), "{said}");
}

#[test]
fn a_field_that_flashes_as_a_whole_is_not_the_end_of_the_game() {
    let flashes = |game: &mut Game, at: Point, ms: u32| {
        jumps(game, at, ms);
        game.shown.truncate(1);
        if game.pressed.len() == 4 {
            let flash = Shown::of((900.0, 500.0), (1200, 600), ms + 20);
            game.shown[0].from = ms + 130;
            game.shown.push(Shown { until: ms + 130, ..flash });
        }
    };
    let field = field(PAGE, one_target(), flashes);
    let said = says(&field.act(json!([click(START), catch(12, 20.0)])));
    assert!(said.starts_with("12 pressed in ") && field.presses() == 13, "{said}");
}

#[test]
fn the_answer_says_in_words_how_it_went_also_when_the_screen_is_watched_after_it() {
    let _one_at_a_time = desktop(&[("Games", 0..1920)]);
    let window = Part { kind: Some(PAGE), ..part(1, "AXWindow", "Practice", whole(), 0) };
    change(|now| now.parts = vec![Part::default(), window]);
    let (app, addr) = served("catch-served");
    looked_at(&app.hub);
    let ground = Page::plain(GROUND);
    // A card that lights up after a while and stays so.
    let _rig = show(
        (&app.hub, &app.settings),
        (HALF, SCREEN),
        |ms| ms > 700,
        move |is_lit, raw| {
            let mut page = ground.clone();
            if *is_lit {
                page.put((840, 440, 120, 120), WHITE);
            }
            *raw = page.raw;
        },
    );
    let (x, y, w, h) = FIELD;
    // In the picture that the AI has, which is half as large as the screen.
    let step = json!({"type": "click", "area": [x / 2, y / 2, w / 2, h / 2], "w": 960, "h": 540});
    let reply = acts(addr, "X-Eyeline-Session: eye-1\r\n", &json!({"actions": [step], "watch": 1}));
    let told: Value = serde_json::from_str(reply.split("\r\n\r\n").nth(1).unwrap()).unwrap();
    assert_eq!((&told["ok"], &told["did"][0]["result"]), (&json!(true), &json!("done")), "{told}");
    let says = told["did"][0]["says"].as_str().unwrap();
    assert!(says.starts_with("1 pressed in ") && says.ends_with("The last one was at 450, 250."), "{says}");
    assert!(told["changes"]["says"].as_str().unwrap().starts_with("Watched for "), "{told}");
    // Any other step has nothing to say.
    let reply = acts(addr, "", &json!({"type": "wait", "ms": 1}));
    assert!(reply.contains(r#"{"by":"background","result":"done"}"#), "{reply}");
}

#[test]
fn a_task_in_the_background_presses_too_and_what_came_while_it_waited_counts() {
    let field = field(PAGE, one_target(), jumps);
    let task = Task { id: "a".into(), name: "The game".into(), running: Some(vec!["a".into()]) };
    let asker = Asker { task, ..asker(Arc::new(|| true)) };
    let steps = json!([click(START), {"type": "wait", "ms": 300}, catch(5, 10.0)]);
    let told = field.input.act(&field.hub, parse_items(&steps).unwrap(), asker);
    assert!(says(&told).starts_with("5 pressed in ") && field.presses() == 6, "{}", says(&told));
    assert_eq!(told.unwrap().len(), 3);
}

/// So many presses went to this part of the screen.
fn presses_on(field: &Field, on: Rect) -> usize {
    field.presses();
    field.game(|game| game.pressed.iter().filter(|(at, _)| on.has(*at)).count())
}

#[test]
fn a_page_that_makes_a_sound_is_still_the_same_page() {
    let called = |page: &str, more: &str| {
        change(|now| {
            now.parts[2].facts.label = format!("{page}{more} - Browser");
            now.parts[3].facts.label = page.into();
        });
    };
    let sounds = move |game: &mut Game, at: Point, ms: u32| {
        jumps(game, at, ms);
        // The browser tells of it in the title of its window for a while.
        match game.pressed.len() {
            3 => called("Practice", " - Audio playing"),
            9 => called("Practice", ""),
            _ => {}
        }
        sleep(Duration::from_millis(60));
    };
    let field = field(PAGE, one_target(), sounds);
    called("Practice", "");
    let said = says(&field.act(json!([click(START), catch(14, 20.0)])));
    assert!(said.starts_with("14 pressed in ") && field.presses() == 15, "{said}");
    // Another page tells its own name, whatever stands in the title beside it.
    let from = field.ms() + 600;
    field.game(|game| game.shown = vec![Shown::target(START, from)]);
    let play = field.begin(catch(40, 20.0));
    field.until_pressed(18);
    called("Practice results", " - Audio playing");
    let told = play.join().unwrap().0.unwrap_err();
    assert!(told.message.contains("the window showed another page, \"Practice results"), "{}", told.message);
}

#[test]
fn what_came_together_with_the_button_that_begins_it_is_not_new() {
    let (start, rules) = ((900.0, 500.0), (1200.0, 300.0));
    let size = (160, 60);
    let at = |(x, y): Point| Rect { x: x - 80.0, y: y - 30.0, w: 160.0, h: 60.0 };
    let field = field(PAGE, Game::default(), move |game, at, ms| match game.shown.iter().any(|one| one.at == start) {
        // The page begins when it is pressed there, and the rules stay where they are.
        true if Shown::of(start, size, 0).frame().has(at) => {
            game.shown.retain(|one| one.at != start);
            game.shown.insert(0, Shown::target((700.0, 650.0), ms + 150));
        }
        true => {}
        false => jumps(game, at, ms),
    });
    let comes = field.ms() + 900;
    field.game(|game| game.shown = [start, rules].map(|at| Shown::of(at, size, comes)).into());
    let page = thread::spawn(move || {
        sleep(Duration::from_millis(500));
        // While it loads, it has another name.
        change(|now| now.parts[2].facts.label = "Loaded".into());
        sleep(Duration::from_millis(400));
        change(|now| {
            now.parts.push(part(2, "AXButton", "Start", at(start), 3));
            now.parts.push(part(2, "AXLink", "How to play", at(rules), 3));
        });
    });
    let begin = json!({"type": "click", "name": "Start", "app": "Games", "within": 1.9});
    let said = says(&field.act(json!([begin, catch(5, 10.0)])));
    page.join().unwrap();
    assert!(said.starts_with("5 pressed in "), "{said}");
    assert_eq!((presses_on(&field, at(rules)), field.presses()), (0, 6), "{said}");
}

/// Real text that stands in the page.
fn text(label: &str, frame: Rect) {
    change(|now| now.parts.push(part(2, "AXStaticText", label, frame, 3)));
}

#[test]
fn a_countdown_before_the_first_target_is_not_counted_and_the_end_is_still_seen() {
    let counts = Rect { x: 470.0, y: 260.0, w: 60.0, h: 80.0 };
    let field = field(PAGE, Game::default(), move |game, at, ms| {
        if counts.has(at) {
            return;
        }
        // The text is gone when the game begins.
        change(|now| now.parts.retain(|part| part.facts.role != "AXStaticText"));
        let hits = game.pressed.iter().filter(|(at, _)| !counts.has(*at)).count();
        if hits < 5 {
            return jumps(game, at, ms);
        }
        game.shown = vec![Shown::of((900.0, 500.0), (190, 60), ms + 20)];
        change(|now| now.parts.push(named("AXButton", "Try again", (190, 60), 3)));
    });
    text("3", counts);
    let from = field.ms() + 700;
    let shades = [[250, 220, 60], [60, 20, 20], [250; 3]];
    let digit = |(i, shade)| {
        let from = from + i as u32 * 700;
        Shown { at: counts.middle(), shape: Shape::Box((60, 80), shade), from, until: from + 700 }
    };
    let digits = shades.into_iter().enumerate().map(digit);
    field.game(|game| game.shown = [Shown::target(START, from + 2200)].into_iter().chain(digits).collect());
    let stop = field.act(catch(30, 15.0)).unwrap_err();
    println!("{}", stop.message);
    assert!(stop.message.starts_with("STOPPED: 5 pressed in "), "{}", stop.message);
    assert!(stop.message.contains("a button \"Try again\" came, which is something else"), "{}", stop.message);
}

#[test]
fn a_score_that_changes_before_the_next_target_comes_is_no_target() {
    const SHADES: [[u8; 3]; 5] = [[250, 220, 60], [60, 20, 20], [240, 60, 200], [20, 220, 40], [220, 30, 30]];
    let score = Rect { x: 320.0, y: 210.0, w: 150.0, h: 40.0 };
    // Real text before targets without a role, the same before real buttons, and a drawn one together with the target, which then
    // stands there alone for long enough.
    for (is_text, is_button, sooner) in [(true, false, 500), (true, true, 500), (false, false, 0)] {
        let counts = move |game: &mut Game, at: Point, ms: u32| {
            if score.has(at) {
                return;
            }
            jumps(game, at, ms);
            game.shown.truncate(1);
            let from = ms + 520;
            game.shown[0].from = from;
            // No target lies over it.
            while game.shown[0].at.1 < 320.0 {
                game.shown[0].at = game.somewhere();
            }
            let hits = game.pressed.iter().filter(|(at, _)| !score.has(*at)).count();
            let shape = Shape::Box((150, 40), SHADES[hits % SHADES.len()]);
            game.shown.push(Shown { shape, ..Shown::of(score.middle(), (150, 40), from - sooner) });
            let target = game.shown[0].frame();
            if is_button {
                change(|now| {
                    now.parts.retain(|part| part.facts.role != "AXButton");
                    now.parts.push(part(2, "AXButton", "Target", target, 3));
                });
            }
        };
        let field = field(PAGE, one_target(), counts);
        if is_text {
            text("Score", score);
        }
        let said = says(&field.act(json!([click(START), catch(8, 20.0)])));
        let on_it = presses_on(&field, score);
        println!("text {is_text}, buttons {is_button}: {on_it} on the score; {said}");
        // Before any target has come nobody can know, and then it is not counted.
        assert!(said.starts_with("8 pressed in ") && on_it <= 1, "{on_it} on the score; {said}");
        assert_eq!(field.presses(), 9 + if is_text { on_it } else { 0 }, "{said}");
    }
}

#[test]
fn what_a_page_tells_of_only_after_the_press_still_ends_it() {
    for (size, after) in [((100, 100), 60), ((130, 70), 20), ((130, 70), 120), ((100, 100), 1200)] {
        let field = field(PAGE, one_target(), jumps);
        then_comes(&field, size, vec![named("AXButton", "Buy now", size, 3)], after);
        let stop = field.act(json!([click(START), catch(30, 10.0)])).map_or_else(|e| e.message, |did| says(&Ok(did)));
        println!("{size:?}, told after {after} ms: {stop}");
        assert!(stop.starts_with("STOPPED: ") && stop.contains("a button \"Buy now\""), "{size:?} {after}: {stop}");
        // Another shape than that of the targets is asked about in time.
        assert!(size.0 == size.1 || field.presses() == 4, "{size:?} {after}: {stop}");
    }
    // Small targets, and a flat button whose sides are not much longer or shorter than theirs.
    let small =
        Game { shown: vec![Shown { shape: Shape::Target(30.0), ..Shown::target(START, 0) }], ..Game::default() };
    let field = self::field(PAGE, small, jumps);
    then_comes(&field, (86, 36), vec![named("AXButton", "Buy now", (86, 36), 3)], 100);
    let stop = field.act(json!([click(START), catch(30, 10.0)])).unwrap_err();
    println!("small ones: {}", stop.message);
    assert!(stop.message.contains("a button \"Buy now\""), "{}", stop.message);
    drop(field);
    // It was the last one that was asked for, and then too.
    let field = self::field(PAGE, one_target(), jumps);
    then_comes(&field, (100, 100), vec![named("AXButton", "Buy now", (100, 100), 3)], 60);
    let stop = field.act(json!([click(START), catch(4, 10.0)])).unwrap_err();
    assert!(stop.look && stop.message.contains("a button \"Buy now\" was there"), "{}", stop.message);
}

#[test]
fn an_end_screen_in_pieces_ends_it_and_so_does_a_named_button_after_ones_without_a_name() {
    // A headline, a picture and a button lie apart on the same ground, and together they are large.
    let field = field(PAGE, one_target(), |game, at, ms| {
        if game.pressed.len() < 4 {
            return jumps(game, at, ms);
        }
        let pieces = [((900.0, 270.0), (900, 120)), ((900.0, 480.0), (500, 220)), ((900.0, 700.0), (420, 110))];
        game.shown = pieces.map(|(at, size)| Shown::of(at, size, ms + 20)).into();
    });
    field.ends(json!([click(START), catch(30, 10.0)]), "a large part of the area changed at once", 4);
    drop(field);
    // The targets are real buttons, only that nobody has given them a name.
    let button = |label: &str, frame: Rect| {
        change(|now| {
            now.parts.retain(|part| part.facts.role != "AXButton");
            now.parts.push(part(2, "AXButton", label, frame, 3));
        });
    };
    let field = self::field(PAGE, one_target(), move |game, at, ms| {
        if game.pressed.len() < 4 {
            jumps(game, at, ms);
            return button("", game.shown[0].frame());
        }
        game.shown = vec![Shown::of((900.0, 500.0), (190, 60), ms + 20)];
        button("Try again", game.shown[0].frame());
    });
    field.ends(json!([click(START), catch(30, 10.0)]), "a button \"Try again\" came, which is something else", 4);
}

#[test]
fn what_opens_where_the_last_target_was_was_not_pressed() {
    let field = field(PAGE, one_target(), |game, at, ms| {
        if game.pressed.len() < 5 {
            return jumps(game, at, ms);
        }
        let button = Rect { x: at.0 - 95.0, y: at.1 - 30.0, w: 190.0, h: 60.0 };
        game.shown = vec![Shown::of(at, (190, 60), ms + 40)];
        change(|now| now.parts.push(part(2, "AXButton", "Continue", button, 3)));
    });
    let said = says(&field.act(json!([click(START), catch(4, 10.0)])));
    assert!(said.starts_with("4 pressed in ") && field.presses() == 5, "{said}");
}

#[test]
fn what_the_last_press_in_one_area_brings_into_the_next_one_is_new_there() {
    let card = (900.0, 940.0);
    let field = field(PAGE, one_target(), move |game, at, ms| {
        if game.pressed.len() < 4 {
            return jumps(game, at, ms);
        }
        game.shown.clear();
        if game.pressed.len() == 4 {
            game.shown.push(Shown::of(card, (120, 80), ms + 20));
        }
    });
    change(|now| now.slow = Duration::from_millis(40));
    let (x, y) = pixels((300.0, 860.0));
    let below = json!({"type": "click", "area": [x, y, 800, 140], "within": 3});
    let said = says(&field.act(json!([click(START), catch(3, 10.0), below])));
    assert!(said.starts_with("1 pressed in "), "{said}");
    assert_eq!((field.presses(), presses_on(&field, Shown::of(card, (120, 80), 0).frame())), (5, 1));
}

#[test]
fn everyday_words_with_which_somebody_agrees_joins_or_saves_are_not_pressed_unasked() {
    for name in
        ["Consent", "I consent", "Got it", "Download", "Follow", "Join now", "Report", "Place bid", "Add to cart"]
            .into_iter()
            .chain(["Redeem", "Start free trial", "Save score", "Vote", "Claim", "Upgrade", "Sell all"])
    {
        let lies = Lies { role: Some("button"), names: vec![name.into()], ..Lies::default() };
        assert_eq!(risky(&lies), Some(format!("a button {name:?}")));
    }
    for name in ["Skip", "Skip ad", "Next", "Play", "Start", "Card 3", "Trial 3 of 10", "Hit me", "Try again"] {
        let lies = Lies { role: Some("button"), names: vec![name.into()], ..Lies::default() };
        assert_eq!(risky(&lies), None, "{name}");
    }
}

#[test]
fn many_cards_that_light_up_together_are_no_dialog() {
    let cards: Vec<Point> =
        [(400, 300), (600, 300), (800, 300), (400, 600), (600, 600)].map(|(x, y)| (f64::from(x), f64::from(y))).into();
    let field = field(PAGE, Game::default(), |game, at, _| game.shown.retain(|one| !one.frame().has(at)));
    let from = field.ms() + 700;
    field.game(|game| game.shown = cards.iter().map(|at| Shown::of(*at, (150, 150), from)).collect());
    let (x, y) = pixels((300.0, 200.0));
    let step = json!({"type": "click", "area": [x, y, 400, 334], "times": 5, "within": 8});
    let said = says(&field.act(step));
    assert!(said.starts_with("5 pressed in ") && field.presses() == 5, "{said}");
}

#[test]
fn whoever_had_to_wait_for_the_worker_looks_again_before_the_press() {
    // While their own order takes long, the target gives way to something that nobody presses unasked.
    let field = field(PAGE, one_target(), |game, at, ms| {
        jumps(game, at, ms);
        if game.pressed.len() == 4 {
            game.shown[0].from = ms + 100;
        }
    });
    let play = field.begin(json!([click(START), catch(30, 10.0)]));
    field.until_pressed(4);
    let (hub, input) = (field.hub.clone(), field.input.clone());
    let theirs = thread::spawn(move || act_as(BAR_SESSION, &input, &hub, json!({"type": "wait", "ms": 400})));
    sleep(Duration::from_millis(250));
    let at = field.game(|game| std::mem::take(&mut game.shown)[0].at);
    let there = Rect { x: at.0 - 95.0, y: at.1 - 30.0, w: 190.0, h: 60.0 };
    change(|now| now.parts.push(part(2, "AXButton", "Delete", there, 3)));
    let from = field.ms();
    field.game(|game| game.shown = vec![Shown::of(at, (190, 60), from)]);
    theirs.join().unwrap().unwrap();
    let stop = play.join().unwrap().0.unwrap_err();
    assert!(stop.message.contains("a button \"Delete\" came"), "{}", stop.message);
    assert_eq!(field.presses(), 4);
}

#[test]
fn what_the_game_has_turned_red_is_no_wrong_entry_and_no_place_is_known_after_it() {
    // The window that the AI has a picture of. In the middle of the game a digit in it turns red, and another one comes.
    let steps =
        |last: Value| json!([click(START), catch(3, 5.0), {"type": "key", "key": "escape", "app": "Games"}, last]);
    let play = |last: Value| {
        let field = field(PAGE, one_target(), |game, at, ms| {
            jumps(game, at, ms);
            if game.pressed.len() == 3 {
                board(|board| {
                    board.wrong = "7";
                    board.holds.insert((30, 20), "4".into());
                });
            }
        });
        let mut digits = Board { chosen: (40, 20), ..Board::default() };
        digits.holds = [((5, 5), "7".into()), ((30, 20), "1".into())].into();
        let rgba = digits.picture(SCREEN, (1280, 720));
        change(|now| now.board = Some(digits));
        let frame = Frame { seq: 0, width: 1280, height: 720, rgba, tiles: Arc::from([]), screen: SCREEN };
        field.input.shown(EYE, Of::Window { number: 2, pid: 2 }, &frame);
        let did = field.act(steps(last)).map(|did| did.len()).map_err(|e| (e.message, e.did.len()));
        change(|now| now.board = None);
        did
    };
    assert_eq!(play(json!({"type": "key", "key": "a", "app": "Games"})), Ok(4));
    let (stop, done) = play(click((1220.0, 820.0))).unwrap_err();
    assert!(done == 3 && stop.contains("the window no longer looks as in your last picture"), "{stop}");
}

#[test]
fn what_comes_while_a_step_before_it_waits_for_their_hands_is_not_new() {
    let card = Shown::of((500.0, 700.0), (160, 60), 0);
    let field = field(PAGE, one_target(), jumps);
    // They work in this very window.
    change(|now| (now.keyboard, now.owner_busy) = (Some(2), true));
    let task = Task { id: "a".into(), name: "The game".into(), running: Some(vec!["a".into()]) };
    let play = thread::spawn({
        let (hub, input, asker) = (field.hub.clone(), field.input.clone(), Asker { task, ..asker(Arc::new(|| true)) });
        move || input.act(&hub, parse_items(&json!([click(START), catch(3, 5.0)])).unwrap(), asker)
    });
    sleep(Duration::from_millis(400));
    let from = field.ms();
    field.game(|game| game.shown.push(Shown { from, ..card }));
    sleep(Duration::from_millis(400));
    assert_eq!(field.presses(), 0);
    change(|now| (now.keyboard, now.owner_busy) = (Some(1), false));
    let said = says(&play.join().unwrap());
    assert!(said.starts_with("3 pressed in "), "{said}");
    assert_eq!((presses_on(&field, card.frame()), field.presses()), (0, 4), "{said}");
}

#[test]
fn what_an_app_says_late_is_not_lost_behind_what_it_says_after_that() {
    let field = field(PAGE, one_target(), jumps);
    let button = named("AXButton", "Buy now", (100, 100), 3);
    let (there, elsewhere) = (button.facts.frame, Rect { x: 400.0, y: 300.0, w: 100.0, h: 100.0 });
    change(|now| now.parts.push(button));
    let mut lookout = Lookout::over(&field.input.elements, Some("Games"), &whole(), &|| true).unwrap();
    for place in [there, elsewhere] {
        lookout.ask_again(place.middle(), &place);
        sleep(Duration::from_millis(50));
    }
    let late = lookout.late();
    assert_eq!(late.iter().filter_map(|(at, lies)| Some((*at, risky(lies)?))).count(), 1);
    assert!(late.len() == 2 && !lookout.is_owed());
}

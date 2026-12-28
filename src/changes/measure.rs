//! What it finds, how fast and for how much, on made-up pages. Nothing is asserted here, because it depends on the computer.
//! Run: cargo test --release changes::measure -- --ignored --nocapture --test-threads=1

use super::tests::{HALF, Page, SCREEN, SIZE, middle, mix, next, small, square};
use super::*;
use crate::capture::rig::show;
use crate::governor::cpu_seconds;
use crate::hub::Hub;
use crate::input::driver::desktop;
use crate::input::tests::{TOKEN, acts, asked, served};
use crate::settings::Store;
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::thread::{scope, sleep};

const FILM: (i32, i32, i32, i32) = (1350, 720, 500, 330);
const DARK: Color = [37, 105, 170];

fn owner() -> Arc<Store> {
    Store::open(std::env::temp_dir().join("eyeline-no-such-settings.json")).unwrap()
}

/// The middle one, one of twenty from the slow end, and the slowest.
fn spread(mut all: Vec<f64>) -> String {
    all.sort_by(f64::total_cmp);
    let at = |part: usize| all.get((all.len() * part / 100).min(all.len().max(1) - 1)).copied().unwrap_or(f64::NAN);
    format!("{:.1} in the middle, {:.1} for 95 of 100, {:.1} at most", at(50), at(95), at(100))
}

/// Which squares lit up, as somebody reads it in the words, and how many other lines there are.
fn read(says: &str) -> (Vec<usize>, usize) {
    let (mut places, mut found, mut others) = (std::collections::BTreeMap::new(), Vec::new(), 0);
    for line in says.lines().filter(|line| line.contains(" s: ")) {
        let words: Vec<&str> = line.split(' ').collect();
        let name = words[2];
        if words[3] == "at" {
            let at = |word: &str| word.trim_end_matches(',').parse::<f64>().unwrap() * 1.5;
            let at = (at(words[4]), at(words[5]));
            let which = (0..9).find(|&i| {
                let there = middle(square(i));
                (there.0 - at.0).abs() < 50.0 && (there.1 - at.1).abs() < 50.0
            });
            places.insert(name.to_string(), which);
        }
        match places[name] {
            Some(square) if line.contains(" turned white for ") => found.push(square),
            _ => others += 1,
        }
    }
    (found, others)
}

/// Flashes in a row on a board that comes after 300 ms, where a light page was before.
#[derive(Clone)]
struct Row {
    plan: Vec<usize>,
    on: u32,
    off: u32,
    /// How long each of them fades in and out, and whether a film plays beside them.
    fade: u32,
    film: bool,
}

/// What is to be seen: the squares that are lit, with how bright they are in tenths, and the number of the film's picture.
type Seen = Option<(Vec<(usize, u32)>, u32)>;

impl Row {
    fn new(seed: &mut u64, (on, off): (u32, u32), fade: u32, film: bool) -> Row {
        let plan = (0..3 + next(seed) % 6).map(|_| (next(seed) % 9) as usize).collect();
        Row { plan, on, off, fade, film }
    }

    fn long(&self) -> u32 {
        1300 + self.plan.len() as u32 * (self.on + self.off) + self.fade
    }

    fn at(&self, ms: u32) -> Seen {
        let bright = |i: usize| {
            let since = f64::from(ms) - f64::from(1000 + i as u32 * (self.on + self.off));
            let left = f64::from(self.on + self.fade) - since;
            let fade = f64::from(self.fade.max(1));
            // Without a fade it is there at once.
            let (up, down) = ((since + f64::from(self.fade == 0)) / fade, left / fade);
            (up.min(down).clamp(0.0, 1.0) * 10.0) as u32
        };
        let lights = self.plan.iter().enumerate().map(|(i, which)| (*which, bright(i))).filter(|light| light.1 > 0);
        (ms >= 300).then(|| (lights.collect(), if self.film { ms / 40 } else { 0 }))
    }

    fn paint(&self, seen: &Seen, board: &Page, light: &Page) -> Page {
        let Some((lights, number)) = seen else { return light.clone() };
        let mut now = board.clone();
        lights.iter().for_each(|&(which, bright)| {
            now.put(square(which), mix(DARK, [255; 3], f64::from(bright) / 10.0));
        });
        if self.film {
            now.film(FILM, *number);
        }
        now
    }

    /// Whether the words tell this row, and whether they tell nothing else but the coming of the board.
    fn is_told(&self, says: &str) -> (bool, bool) {
        let (found, others) = read(says);
        if (found != self.plan || others > 1) && std::env::var_os("SHOW").is_some() {
            println!("{}/{} fades {}: {:?}, read {found:?}\n{says}", self.on, self.off, self.fade, self.plan);
        }
        (found == self.plan, found == self.plan && others <= 1)
    }
}

fn counted(title: &str, told: &[(bool, bool)]) {
    let (right, clean) = (told.iter().filter(|one| one.0).count(), told.iter().filter(|one| one.1).count());
    println!("{title}: {right} of {} rows read right, {clean} with nothing else", told.len());
}

/// Rows of flashes on a clock of their own, which looks as evenly as is said.
#[test]
#[ignore = "takes a minute"]
fn rows_by_a_clock() {
    let (board, light) = (Page::board(HALF), Page::plain([240; 3]));
    for film in [false, true] {
        for (every, fade, is_short) in [
            (33..34, 50, false),
            (33..71, 50, false),
            (66..67, 50, false),
            (66..101, 50, false),
            (33..71, 150, false),
            (66..101, 150, false),
            (33..41, 0, true),
            (33..41, 50, true),
        ] {
            let mut seed = 99;
            let one = |i: usize| {
                let times = if is_short { (100, 100) } else { TIMES[i % 3] };
                let row = Row::new(&mut seed, times, fade, film);
                let changes = Changes::default();
                changes.begin();
                let (began, mut ms, mut last) = (Instant::now(), 0, None);
                while ms < row.long() {
                    let now = row.at(ms);
                    if last.as_ref() != Some(&now) {
                        let page = row.paint(&now, &board, &light);
                        changes.look(&page.raw, HALF, SCREEN, None, began + Duration::from_millis(ms.into()));
                        last = Some(now);
                    }
                    ms += every.start + (next(&mut seed) % u64::from(every.end - every.start)) as u32;
                }
                let end = began + Duration::from_millis(row.long().into());
                row.is_told(&changes.told(began, end, &small(), &[], |_| true).says)
            };
            let told: Vec<_> = (0..120).map(one).collect();
            counted(&format!("a look every {every:?} ms, fades {fade} ms, short {is_short}, film {film}"), &told);
        }
    }
}

/// How long a flash and the pause after it take.
const TIMES: [(u32, u32); 3] = [(200, 200), (300, 200), (500, 250)];

/// The same through the real loop, in real time, eight screens beside each other.
#[test]
#[ignore = "takes ten minutes"]
fn rows_of_flashes() {
    for (fps, film) in [(20.0f32, false), (30.0, false), (20.0, true), (30.0, true)] {
        let results: Vec<_> = scope(|all| {
            let asks = |lane: u64| {
                move || {
                    let mut seed = 88_172_645_463_325_252u64.wrapping_mul(lane * 2 + 1) ^ u64::from(fps.to_bits());
                    let one = |i: usize| shown(fps, Row::new(&mut seed, TIMES[i % 3], 50, film));
                    (0..30).map(one).collect::<Vec<_>>()
                }
            };
            let lanes: Vec<_> = (0..8).map(|lane| all.spawn(asks(lane))).collect();
            lanes.into_iter().flat_map(|lane| lane.join().unwrap()).collect()
        });
        counted(
            &format!("{fps} looks asked for, film {film}"),
            &results.iter().map(|one: &((bool, bool), f64)| one.0).collect::<Vec<_>>(),
        );
        println!("looks a second {}", spread(results.iter().map(|one| one.1).collect()));
    }
}

fn shown(fps: f32, row: Row) -> ((bool, bool), f64) {
    let (hub, owner) = (Hub::new(), owner());
    let begins = Arc::new(AtomicU32::new(u32::MAX));
    let (from, seen, painted) = (begins.clone(), row.clone(), row.clone());
    let shows = move |ms: u32| seen.at(ms.saturating_sub(from.load(Relaxed)));
    let (board, light) = (Page::board(SIZE), Page::new(SIZE, [240; 3]));
    let rig = show((&hub, &owner), (SIZE, SCREEN), shows, move |now, raw| {
        *raw = painted.paint(now, &board, &light).raw;
    });
    let _watch = hub.watch();
    hub.set_limit(fps);
    assert!(hub.changes.has_looked(Duration::from_secs(5)));
    let began = Instant::now();
    begins.store(rig.began.elapsed().as_millis() as u32, Relaxed);
    sleep(Duration::from_millis(row.long().into()));
    let told = hub.changes.told(began, Instant::now(), &small(), &[], |_| true);
    (row.is_told(&told.says), told.looks as f64 * 1000.0 / f64::from(row.long()))
}

/// Press Start, and one square lights up a second later: one request, through the server.
#[test]
#[ignore = "takes a minute"]
fn a_flash_after_the_press() {
    let _one_at_a_time = desktop(&[("Games", 0..2020)]);
    let (mut right, mut took, mut alone) = (0, Vec::new(), Vec::new());
    for run in 0..20usize {
        let (app, addr) = served(&format!("measure-press-{run}"));
        let which = run * 7 % 9;
        let pressed = AtomicU32::new(u32::MAX);
        lock(&crate::input::driver::DESKTOP).got.clear();
        let shows = move |ms: u32| {
            let got = |got: &String| got.contains("press");
            if pressed.load(Relaxed) == u32::MAX && lock(&crate::input::driver::DESKTOP).got.iter().any(got) {
                pressed.store(ms, Relaxed);
            }
            (1000..1300).contains(&ms.saturating_sub(pressed.load(Relaxed)))
        };
        let page = Page::board(SIZE);
        let rig = show((&app.hub, &app.settings), (SIZE, SCREEN), shows, move |is_lit, raw| {
            let color = if *is_lit { [255; 3] } else { DARK };
            *raw = page.clone().with(square(which), color).raw;
        });
        let pictures = app.hub.join(30.0);
        while app.hub.latest().is_none() {
            sleep(Duration::from_millis(2));
        }
        drop(pictures);
        let began = Instant::now();
        let act = json!({"actions": [{"type": "click", "x": 200, "y": 600}], "watch": 2});
        let reply = acts(addr, "", &act);
        took.push(began.elapsed().as_secs_f64() * 1e3 - 2000.0);
        let told: Value = serde_json::from_str(reply.split("\r\n\r\n").nth(1).unwrap()).unwrap();
        let (found, others) = read(told["changes"]["says"].as_str().unwrap());
        right += usize::from(found == [which] && others == 0);
        let began = Instant::now();
        acts(addr, "", &json!({"actions": act["actions"]}));
        alone.push(began.elapsed().as_secs_f64() * 1e3);
        if run == 0 {
            println!("{}", told["changes"]["says"].as_str().unwrap());
        }
        drop(rig);
    }
    println!("{right} of 20 right; the request took this much longer than the 2 s, in ms: {}", spread(took));
    println!("the same press without watching takes {}", spread(alone));
}

/// Looks a second while everything on the screen moves, the governor holds the engine to 5 %, the tiny model reads sentences
/// and the controls are listed again and again.
#[test]
#[ignore = "takes half a minute"]
fn looks_while_the_engine_is_busy() {
    let _one_at_a_time = desktop(&[("Games", 0..2020)]);
    for is_busy in [false, true] {
        let (app, addr) = served(&format!("measure-busy-{is_busy}"));
        crate::governor::spawn(app.hub.clone(), 5.0);
        let _watch = app.hub.watch();
        let _rig = moving(&app.hub);
        let is_over = std::sync::atomic::AtomicBool::new(false);
        scope(|all| {
            for path in ["/order", "/elements"] {
                let is_over = &is_over;
                all.spawn(move || {
                    let order =
                        json!({"text": "press the blue button next to the list", "is_over": true, "presses": true});
                    while is_busy && !is_over.load(Relaxed) {
                        let body = if path == "/order" { order.to_string() } else { String::new() };
                        asked(addr, if body.is_empty() { "GET" } else { "POST" }, path, TOKEN, &body);
                    }
                });
            }
            let mut line = Vec::new();
            for _ in 0..10 {
                let (count, cpu, began) = (lock(&app.hub.changes.kept).count, cpu_seconds(), Instant::now());
                sleep(Duration::from_secs(1));
                let time = began.elapsed().as_secs_f64();
                let looks = (lock(&app.hub.changes.kept).count - count) as f64 / time;
                line.push(format!("{looks:.0}/{:.0} %", (cpu_seconds() - cpu) / time * 100.0));
            }
            is_over.store(true, Relaxed);
            println!(
                "busy {is_busy}, limit {:.1}: looks and processor in each second {}",
                app.hub.limit(),
                line.join("  ")
            );
        });
    }
}

/// Everything changes, sixty times a second.
fn moving(hub: &Arc<Hub>) -> crate::capture::rig::Rig {
    let pages = [[20u8; 3], [90, 160, 60], [240, 240, 235], [200, 40, 40]].map(|color| Page::new(SIZE, color).raw);
    show((hub, &owner()), (SIZE, SCREEN), |ms| ms / 16 % 4, move |which, raw| raw.clone_from(&pages[*which as usize]))
}

/// Processor time of one look, and of the whole loop with what it takes to have a picture at all.
#[test]
#[ignore = "takes half a minute"]
fn what_it_costs() {
    for size in [(1280, 720), (1920, 1080), (2560, 1440), (3840, 2160)] {
        let screen = ScreenGeom { width: size.0, height: size.1, ..SCREEN };
        let bytes = size.0 as usize * size.1 as usize * 4;
        let pictures = [vec![30u8; bytes], vec![220u8; bytes]];
        for (title, moves) in [("everything changes", 1), ("nothing changes", 0)] {
            let changes = Changes::default();
            changes.begin();
            let began = Instant::now();
            let took = (0..300).map(|i| {
                let from = Instant::now();
                let at = began + Duration::from_millis(33 * i);
                changes.look(&pictures[i as usize % 2 * moves], size, screen, Some((50.0, 50.0)), at);
                from.elapsed().as_secs_f64() * 1e3
            });
            let took = spread(took.collect());
            let from = Instant::now();
            changes.told(began, began + Duration::from_secs(10), &small(), &[], |_| true);
            let tells = from.elapsed().as_secs_f64() * 1e3;
            println!("{size:?}, {title}: ms for a look {took}; to tell it {tells:.1}; {} KB", changes.bytes() / 1024);
        }
    }
    for (title, watches) in [("watched", true), ("as pictures, 30 a second", false)] {
        let hub = Hub::new();
        let _wants = watches.then(|| hub.watch());
        let _pictures = (!watches).then(|| hub.join(30.0));
        let _rig = moving(&hub);
        sleep(Duration::from_millis(500));
        let (cpu, began, count) = (cpu_seconds(), Instant::now(), hub.captured.load(Relaxed));
        sleep(Duration::from_secs(5));
        let time = began.elapsed().as_secs_f64();
        println!(
            "everything changes, {title}: {:.1} a second, {:.1} % of one core with painting the made-up screen",
            (hub.captured.load(Relaxed) - count) as f64 / time,
            (cpu_seconds() - cpu) / time * 100.0
        );
    }
}

/// A target that jumps as soon as it was pressed, through the real loop: how soon it is known after its picture came.
#[test]
#[ignore = "takes a minute"]
fn a_target_that_jumps() {
    for radius in [50.0, 24.0, 12.0] {
        for (film, fade) in [(false, 0), (false, 100), (true, 0)] {
            let (hub, owner) = (Hub::new(), owner());
            let _watch = hub.watch();
            // Where it is, since when, and what was there before.
            let now = Arc::new(Mutex::new(((500.0, 400.0), 0u32)));
            let there = now.clone();
            let shows = move |ms: u32| {
                let (at, since) = *lock(&there);
                let age = ms.saturating_sub(since);
                let bright = (age * 10).checked_div(fade).unwrap_or(10).min(10);
                (at, if ms < since { 0 } else { bright }, if film { ms / 40 } else { 0 })
            };
            let page = Page::new(SIZE, [43, 135, 209]);
            let rig = show((&hub, &owner), (SIZE, SCREEN), shows, move |(at, bright, number), raw| {
                let mut now = page.clone();
                now.target(*at, radius, f64::from(*bright) / 10.0);
                if film {
                    now.film(FILM, *number);
                }
                *raw = now.raw;
            });
            assert!(hub.changes.has_looked(Duration::from_secs(5)));
            sleep(Duration::from_millis(400));
            let mut news = hub.changes.news(Rect { x: 200.0, y: 150.0, w: 1500.0, h: 550.0 });
            let (mut seed, mut hits, mut besides, mut nothing) = (77 + radius as u64, 0, 0, 0);
            let (mut answers, mut presses) = (Vec::new(), Vec::new());
            news.pressed_at((500.0, 400.0));
            for _ in 0..50 {
                let at = ((260 + next(&mut seed) % 1380) as f64, (210 + next(&mut seed) % 430) as f64);
                let comes = rig.began.elapsed().as_millis() as u32 + 20 + (next(&mut seed) % 30) as u32;
                *lock(&now) = (at, comes);
                let found = news.next(Instant::now() + Duration::from_secs(1), || Ok::<_, ()>(())).unwrap();
                let known = Instant::now();
                match found {
                    None => nothing += 1,
                    Some(place) => {
                        answers.push(known.duration_since(place.at).as_secs_f64() * 1e3);
                        let since = known.saturating_duration_since(rig.began + Duration::from_millis(comes.into()));
                        presses.push(since.as_secs_f64() * 1e3);
                        let is_hit = (place.x - at.0).hypot(place.y - at.1) <= radius;
                        (hits, besides) = if is_hit { (hits + 1, besides) } else { (hits, besides + 1) };
                        news.pressed(&place);
                    }
                }
            }
            println!(
                "target of {} pixels, fades in for {fade} ms, film {film}: {hits} of 50 hit, {besides} beside it, {nothing} not \
                 seen; ms from the picture to the answer {}; from its coming {}",
                2.0 * radius,
                spread(answers),
                spread(presses)
            );
        }
    }
}

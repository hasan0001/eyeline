//! A board, as a page draws one, on which steps go wrong in every way that costs an owner their game.

use super::*;
use crate::hub::Hub;
use crate::input::driver::{Board, DESKTOP, Desktop, desktop};
use crate::input::tests::{TOKEN, act_with, acts, published_frame, served};
use crate::input::{ActError, Asker, By, How, Input, Outcome, Task};
use crate::quiet::desk::Part;
use crate::settings::Store;
use serde_json::{Value, json};
use std::sync::{Arc, MutexGuard};
use std::thread;

/// The window of the board, behind the one in which the owner works.
const WINDOW: ScreenGeom = ScreenGeom { x: 80, y: 40, width: 400, height: 400 };
pub(in crate::input) const NUMBER: i64 = 1;
const PAGE: Kind = Kind::Chromium { takes_clicks: true, electron: false };

pub(in crate::input) struct Game {
    hub: Arc<Hub>,
    pub input: Input,
    _turn: MutexGuard<'static, ()>,
}

pub(in crate::input) fn change<T>(f: impl FnOnce(&mut Desktop) -> T) -> T {
    f(&mut lock(&DESKTOP))
}

pub(in crate::input) fn board<T>(f: impl FnOnce(&mut Board) -> T) -> T {
    change(|now| f(now.board.as_mut().unwrap()))
}

/// The squares in reading order hold these digits. A point is an empty one.
pub(in crate::input) fn fill(board: &mut Board, digits: &str) {
    let squares = (0..).map(|i| (3 + i % 8, 2 + i / 8));
    let digits = squares.zip(digits.chars()).filter(|(_, digit)| *digit != '.');
    board.holds = digits.map(|(square, digit)| (square, digit.to_string())).collect();
}

pub(in crate::input) const OLD: &str = "..3.2.6.9..3.5..1..18.64....81.29..7.......8..67.82....26.95..";
pub(in crate::input) const NEW: &str = "5..7..1..2..9..84..4..6..3.8..1..2..7..5..9..1..8..4..6..2..75";
/// Squares that are empty on both.
pub(in crate::input) const EMPTY: [(i32, i32); 3] = [(4, 2), (5, 3), (5, 4)];

pub(in crate::input) fn game() -> Game {
    let _turn = desktop(&[("Browser", 0..2020), ("Games", 0..2020)]);
    let frame = Rect { x: 80.0, y: 40.0, w: 400.0, h: 400.0 };
    let part = |role: &str, label: &str, frame, inside| {
        let facts = Facts { role: role.into(), label: label.into(), enabled: true, frame, ..Facts::default() };
        Part { pid: 2, inside, facts, ..Part::default() }
    };
    let mut window = Part { kind: Some(PAGE), ..part("AXWindow", "Board", frame, 0) };
    window.facts.focused = true;
    let button = Rect { x: 90.0, y: 44.0, w: 60.0, h: 10.0 };
    let button = Part { can: &["AXPress"], ..part("AXButton", "New game", button, 1) };
    change(|now| {
        now.parts = vec![Part::default(), window, part("AXImage", "", frame, 1), button];
        let mut board = Board { chosen: (9, 9), ..Board::default() };
        fill(&mut board, OLD);
        now.board = Some(board);
    });
    let hub = Hub::new();
    published_frame(&hub, 1);
    let owner = Store::open(std::env::temp_dir().join("eyeline-no-such-settings.json")).unwrap();
    Game { input: Input::start(true, owner).ok().unwrap(), hub, _turn }
}

pub(in crate::input) fn step(kind: &str, (column, row): (i32, i32)) -> Value {
    let pixel = |square: i32, corner: i32| square * 40 + 20 - corner;
    json!({"type": kind, "x": pixel(column, 80), "y": pixel(row, 40), "window": NUMBER, "app": "Games"})
}

pub(in crate::input) fn entry(square: (i32, i32), text: &str) -> Value {
    let mut step = step("type", square);
    step["text"] = text.into();
    step
}

pub(in crate::input) fn key(key: &str) -> Value {
    json!({"type": "key", "key": key, "app": "Games"})
}

fn new_game() -> Value {
    json!({"type": "click", "name": "New game", "app": "Games"})
}

impl Game {
    /// The AI gets a picture of the window as it is now.
    pub fn look(&self) {
        self.show(Of::Window { number: NUMBER, pid: 2 }, WINDOW, (400, 400));
    }

    fn show(&self, of: Of, screen: ScreenGeom, (width, height): (u32, u32)) {
        let rgba = board(|board| board.picture(screen, (width, height)));
        self.input.shown("ai", of, &Frame { seq: 0, width, height, rgba, tiles: Arc::from([]), screen });
    }

    pub fn act(&self, steps: Value) -> Result<Vec<Outcome>, ActError> {
        self.act_so(steps, Care::default())
    }

    pub fn act_so(&self, steps: Value, care: Care) -> Result<Vec<Outcome>, ActError> {
        act_with("ai", care, &self.input, &self.hub, steps)
    }

    /// The steps end with these words after so many were done, and the AI is told to look.
    fn stops(&self, steps: Value, done: usize, says: &str) {
        self.stops_so(steps, Care::default(), done, says);
    }

    fn stops_so(&self, steps: Value, care: Care, done: usize, says: &str) {
        let stop = self.act_so(steps, care).unwrap_err();
        assert!(stop.message.starts_with(says), "{}", stop.message);
        assert_eq!((stop.status, stop.look, stop.did.len()), (409, true, done), "{}", stop.message);
    }
}

/// What was typed, in order.
fn typed() -> Vec<String> {
    let got = change(|now| std::mem::take(&mut now.got));
    got.iter()
        .filter_map(|got| got.strip_prefix("Games got posted "))
        .filter(|got| got.len() == 1)
        .map(str::to_string)
        .collect()
}

fn soon(after: u64, f: impl FnOnce(&mut Board) + Send + 'static) {
    change(|now| {
        now.next = Some(Box::new(move |_| {
            thread::spawn(move || {
                sleep(Duration::from_millis(after));
                board(f);
            });
        }));
    });
}

#[test]
fn a_board_that_came_on_its_own_after_the_picture_gets_not_one_entry() {
    let game = game();
    for of in ["window", "screen"] {
        board(|board| fill(board, OLD));
        match of {
            "window" => game.look(),
            _ => game.show(Of::Screen, ScreenGeom { x: 0, y: 0, width: 960, height: 540 }, (640, 360)),
        }
        // As on a real page: `act` has answered with the old board, and the new one came a moment later.
        board(|board| fill(board, NEW));
        // The place of the first step is as empty as before.
        let row = json!([entry(EMPTY[0], "7"), entry(EMPTY[1], "8"), entry(EMPTY[2], "9")]);
        game.stops(row.clone(), 0, "STOPPED before step 1 of 3: the window no longer looks as in your last picture");
        game.stops(json!([entry(EMPTY[0], "7")]), 0, "STOPPED before step 1 of 1: ");
        game.stops(json!([step("click", EMPTY[0])]), 0, "STOPPED before step 1 of 1: ");
        assert_eq!(typed(), [""; 0], "{of}");
        // The answer comes with a new picture, and the AI goes on at once.
        game.look();
        assert_eq!(game.act(row).unwrap().len(), 3);
        assert_eq!(typed(), ["7", "8", "9"]);
    }
}

#[test]
fn after_new_game_no_entry_of_the_old_board_goes_out_also_when_the_new_one_takes_a_moment() {
    let game = game();
    for after in [0, 40, 120] {
        board(|board| fill(board, OLD));
        game.look();
        soon(after, |board| fill(board, NEW));
        let row = json!([new_game(), entry(EMPTY[0], "7"), entry(EMPTY[1], "8")]);
        game.stops(row, 1, "STOPPED before step 2 of 3: the window no longer looks");
        assert_eq!(typed(), [""; 0], "{after} ms");
    }
    // One that takes longer than anybody waits gets one entry at most.
    board(|board| fill(board, OLD));
    game.look();
    soon(500, |board| fill(board, NEW));
    let row: Vec<_> = (0..8).map(|i| entry(EMPTY[i % 3], "7")).collect();
    let stop = game.act(json!([vec![new_game()], row].concat())).unwrap_err();
    assert!(stop.look && stop.message.contains("changed far beyond") || stop.message.contains("no longer looks"));
}

#[test]
fn the_first_wrong_entry_is_the_last_one() {
    let game = game();
    board(|board| board.wrong = "9");
    game.look();
    let row = json!([entry(EMPTY[0], "7"), entry(EMPTY[1], "9"), entry(EMPTY[2], "9")]);
    game.stops(row, 2, "STOPPED after step 2 of 3: something red appeared, which usually means that this was wrong.");
    assert_eq!(typed(), ["7", "9"]);
    // Another wrong one in its place is red too, although the place was red before.
    game.look();
    game.stops(json!([entry(EMPTY[1], "9"), entry(EMPTY[2], "9")]), 1, "STOPPED after step 1 of 2: nothing appeared");
    board(|board| board.wrong = "98");
    game.look();
    game.stops(json!([entry(EMPTY[1], "8"), entry(EMPTY[2], "9")]), 1, "STOPPED after step 1 of 2: something red");
    // What is put right stays so.
    game.look();
    assert_eq!(game.act(json!([entry(EMPTY[1], "4"), entry(EMPTY[2], "5")])).unwrap().len(), 2);
}

#[test]
fn a_text_that_goes_elsewhere_or_nowhere_is_the_last_one() {
    let game = game();
    game.look();
    board(|board| (board.deaf, board.chosen) = (true, (10, 2)));
    let row = json!([entry(EMPTY[0], "7"), entry(EMPTY[1], "8")]);
    game.stops(row, 1, "STOPPED after step 1 of 2: nothing appeared where that was typed.");
    assert_eq!(typed(), ["7"]);
    // A click and the key after it are one entry.
    game.look();
    let row = json!([step("click", EMPTY[0]), {"type": "wait", "ms": 1}, key("5"), step("click", EMPTY[1]), key("6")]);
    game.stops(row, 3, "STOPPED after step 3 of 5: nothing appeared");
    assert_eq!(typed(), ["5"]);
}

#[test]
fn a_message_that_opens_ends_the_row() {
    let game = game();
    game.look();
    change(|now| {
        now.next = Some(Box::new(|now| now.next = Some(Box::new(|now| now.board.as_mut().unwrap().message = true))));
    });
    let row = json!([entry((7, 8), "7"), entry(EMPTY[1], "8"), entry(EMPTY[2], "9")]);
    game.stops(row, 1, "STOPPED after step 1 of 3: the window changed far beyond that step, such as a message");
    assert_eq!(typed(), ["7"]);
}

#[test]
fn a_whole_row_goes_through_while_a_clock_ticks_and_every_step_marks_other_cells() {
    let game = game();
    game.look();
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let ticks = thread::spawn({
        let stop = stop.clone();
        move || {
            while !stop.load(std::sync::atomic::Ordering::SeqCst) {
                board(|board| board.clock += 1);
                sleep(Duration::from_millis(30));
            }
        }
    });
    let empty: Vec<_> = board(|board| {
        (0..64).map(|i| (3 + i % 8, 2 + i / 8)).filter(|square| !board.holds.contains_key(square)).take(12).collect()
    });
    let row: Vec<_> = empty.iter().map(|square| entry(*square, "5")).collect();
    let (began, before) = (Instant::now(), change(|now| now.looks));
    let done = game.act(json!(row));
    let looks = change(|now| now.looks) - before;
    let watched = began.elapsed();
    stop.store(true, std::sync::atomic::Ordering::SeqCst);
    ticks.join().unwrap();
    assert_eq!(done.unwrap().len(), empty.len());
    let began = Instant::now();
    game.act_so(json!(row), Care { check: false, ..Care::default() }).unwrap();
    let alone = began.elapsed();
    println!("{} steps took {watched:?} with {looks} looks, and {alone:?} without the check", empty.len());
    let began = Instant::now();
    (0..10).for_each(|_| game.look());
    println!("one look takes {:?} here, most of it to draw the board", began.elapsed() / 10);
}

/// As a page does when a row, a column or a box is complete.
const WAVE: Duration = Duration::from_millis(450);

fn wave(board: &mut Board) {
    board.waves = Some(Instant::now() + WAVE);
}

#[test]
fn a_wave_over_the_board_is_waited_for_and_a_message_after_it_still_stops() {
    let game = game();
    let row = || {
        json!((0..6).map(|i| entry([EMPTY[0], EMPTY[1], EMPTY[2], (4, 7), (7, 8), (3, 5)][i], "7")).collect::<Vec<_>>())
    };
    game.look();
    soon(5, wave);
    assert_eq!(game.act(row()).map_err(|e| e.message).unwrap().len(), 6);
    // It begins while the picture is taken for the AI, and is over when the AI acts.
    board(|board| fill(board, OLD));
    board(wave);
    game.look();
    sleep(Duration::from_millis(60));
    game.look();
    sleep(WAVE);
    assert_eq!(game.act(row()).map_err(|e| e.message).unwrap().len(), 6);
    // It goes on when the AI acts, and a new board is there at its end.
    board(|board| fill(board, OLD));
    game.look();
    board(|board| {
        wave(board);
        fill(board, NEW);
    });
    typed();
    let began = Instant::now();
    game.stops(row(), 0, "STOPPED before step 1 of 6: ");
    assert!(began.elapsed() < Duration::from_millis(2500), "{:?}", began.elapsed());
    assert_eq!(typed(), [""; 0]);
}

#[test]
fn what_the_steps_leave_behind_elsewhere_does_not_add_up() {
    let game = game();
    game.look();
    let empty: Vec<_> = board(|board| {
        (0..64).map(|i| (3 + i % 8, 2 + i / 8)).filter(|square| !board.holds.contains_key(square)).take(9).collect()
    });
    // After each entry two digits somewhere else become others, as marks and sums do.
    fn change_two(now: &mut Desktop, round: usize) {
        let board = now.board.as_mut().unwrap();
        let full: Vec<_> = board.holds.iter().filter(|(_, digit)| *digit != "7").map(|(square, _)| *square).collect();
        for i in 0..2 {
            board.holds.insert(full[(round * 2 + i) % full.len()], ["1", "4", "8"][round % 3].into());
        }
        let next = move |now: &mut Desktop| change_two(now, round + 1);
        now.next = Some(Box::new(move |now| now.next = Some(Box::new(next))));
    }
    change(|now| now.next = Some(Box::new(|now| now.next = Some(Box::new(|now| change_two(now, 0))))));
    let row: Vec<_> = empty.iter().map(|square| entry(*square, "7")).collect();
    assert_eq!(game.act(json!(row)).map_err(|e| e.message).unwrap().len(), 9);
}

#[test]
fn an_app_that_draws_its_own_canvas_may_draw_in_red() {
    let game = game();
    let drag = |y: i32| json!({"type": "drag", "from": [100, y], "to": [300, y], "window": NUMBER, "app": "Games"});
    for (kind, goes_on) in [(Kind::Canvas, true), (PAGE, false)] {
        board(|board| (board.wrong, board.chosen) = ("", (9, 9)));
        change(|now| now.parts[1].kind = Some(kind));
        game.look();
        // It is where the drag went.
        change(|now| now.next = Some(Box::new(|now| now.board.as_mut().unwrap().wrong = "3")));
        match goes_on {
            true => assert_eq!(game.act(json!([drag(100), drag(200)])).map_err(|e| e.message).unwrap().len(), 2),
            false => game.stops(json!([drag(100), drag(200)]), 1, "STOPPED after step 1 of 2: something red"),
        }
    }
}

#[test]
fn what_opens_at_a_field_is_no_reason_for_the_next_key_but_one_for_the_next_place() {
    let game = game();
    for (then, stops) in [(key("return"), false), (entry(EMPTY[2], "8"), true)] {
        board(|board| {
            fill(board, OLD);
            board.list = false;
        });
        game.look();
        change(|now| {
            now.next = Some(Box::new(|now| now.next = Some(Box::new(|now| now.board.as_mut().unwrap().list = true))));
        });
        let row = json!([entry(EMPTY[0], "7"), then]);
        match stops {
            true => game.stops(row, 1, "STOPPED before step 2 of 2: the window no longer looks"),
            false => assert_eq!(game.act(row).unwrap().len(), 2),
        }
    }
}

#[test]
fn whoever_draws_in_red_switches_the_check_off_and_without_a_picture_nothing_is_said() {
    let game = game();
    board(|board| board.wrong = "9");
    game.look();
    board(|board| fill(board, NEW));
    let row = || json!([entry(EMPTY[0], "9"), entry(EMPTY[1], "9"), entry(EMPTY[2], "9")]);
    let off = Care { check: false, ..Care::default() };
    let before = change(|now| now.looks);
    assert_eq!(game.act_so(row(), off).unwrap().len(), 3);
    assert_eq!(change(|now| now.looks), before);
    game.look();
    change(|now| now.board = None);
    let sent = Outcome::of(By::Background, How::Sent);
    assert_eq!(game.act(row()).unwrap(), vec![sent; 3]);
}

#[test]
fn the_steps_of_a_script_are_one_row_and_count_from_its_start() {
    let game = game();
    board(|board| board.wrong = "9");
    game.look();
    let part = |before, more| Care { before, more, ..Care::default() };
    assert_eq!(game.act_so(json!([entry(EMPTY[0], "7")]), part(0, true)).unwrap().len(), 1);
    // The window changes on its own while the script thinks.
    board(|board| fill(board, NEW));
    game.stops_so(json!([entry(EMPTY[1], "8")]), part(1, true), 0, "STOPPED before step 2 of 2: ");
    game.look();
    // More comes after it, so its last step is watched too.
    game.stops_so(json!([entry(EMPTY[1], "9")]), part(12, true), 1, "STOPPED after step 13 of 13: something red");
    assert_eq!(typed(), ["7", "9"]);
}

#[test]
fn the_real_mouse_is_watched_as_well() {
    let game = game();
    game.look();
    board(|board| fill(board, NEW));
    let mouse = |mut step: Value| {
        step["mode"] = "mouse".into();
        step
    };
    let row = json!([mouse(entry(EMPTY[0], "7")), mouse(entry(EMPTY[1], "9")), mouse(entry(EMPTY[2], "8"))]);
    game.stops(row.clone(), 0, "STOPPED before step 1 of 3: ");
    board(|board| board.wrong = "9");
    game.look();
    game.stops(row, 2, "STOPPED after step 2 of 3: something red");
    let got = change(|now| std::mem::take(&mut now.got));
    assert_eq!(got.iter().filter(|got| got.contains('"')).count(), 2, "{got:?}");
}

#[test]
fn an_ai_is_judged_by_its_own_pictures_and_the_ai_of_the_eye_by_those_of_the_eye() {
    let game = game();
    game.look();
    board(|board| fill(board, NEW));
    let rgba = board(|board| board.picture(WINDOW, (400, 400)));
    let now = Frame { seq: 0, width: 400, height: 400, rgba, tiles: Arc::from([]), screen: WINDOW };
    // Somebody else looks at the same window.
    game.input.shown("other", Of::Window { number: NUMBER, pid: 2 }, &now);
    game.stops(json!([entry(EMPTY[0], "7")]), 0, "STOPPED before step 1 of 1: ");
    game.input.shown(crate::input::BAR_SESSION, Of::Window { number: NUMBER, pid: 2 }, &now);
    board(|board| fill(board, OLD));
    let stop = act_with("eye-1", Care::default(), &game.input, &game.hub, json!([entry(EMPTY[0], "7")])).unwrap_err();
    assert!(stop.look && typed().is_empty());
}

#[test]
fn over_http_every_picture_that_somebody_gets_counts_and_the_answer_says_that_it_has_to_look() {
    let _game = game();
    let (app, addr) = served("guard");
    let screen = ScreenGeom { x: 0, y: 0, width: 960, height: 540 };
    let publish = |seq| {
        let rgba = board(|board| board.picture(screen, (640, 360)));
        app.hub.publish(Frame { seq, width: 640, height: 360, rgba, tiles: Arc::from(vec![seq; 576]), screen });
    };
    let who = "X-Eyeline-Session: ai\r\n";
    let get = |more: &str, headers: &str| {
        let reply = asked_raw(addr, &format!("/frame?preset=claude{more}"), headers);
        assert!(reply.starts_with(b"HTTP/1.1 200 "), "{}", String::from_utf8_lossy(&reply));
    };
    let place = |at: i32| (f64::from(at) * 40.0 + 20.0) / 1.5;
    let entry = |(column, row): (i32, i32), text: &str| json!({"type": "type", "x": place(column), "y": place(row), "text": text, "app": "Games"});
    publish(1);
    get("", who);
    board(|board| fill(board, NEW));
    let row = json!([entry(EMPTY[0], "7"), entry(EMPTY[1], "8")]);
    // Neither of these gives the AI a picture of the new board.
    publish(2);
    get("&unseen=1", who);
    get("&max_w=64&max_h=64", who);
    get("", "X-Eyeline-Session: other\r\n");
    let refused = acts(addr, who, &json!({"actions": row, "before": 4}));
    assert!(refused.starts_with("HTTP/1.1 409 ") && refused.contains("\"look\":true"), "{refused}");
    assert!(refused.contains("STOPPED before step 5 of 6: ") && refused.contains("\"did\":[]"), "{refused}");
    // The user said stop: that is no reason to look.
    app.input.halt(None);
    assert!(!acts(addr, "X-Eyeline-Session: eye-1\r\n", &row).contains("look"));
    app.input.lift(None);
    let bad = acts(addr, who, &json!({"actions": row, "check": "no"}));
    assert!(bad.starts_with("HTTP/1.1 400 ") && bad.contains("bad check"), "{bad}");
    assert_eq!(typed(), [""; 0]);
    get("", who);
    let done = acts(addr, who, &row);
    assert!(done.starts_with("HTTP/1.1 200 "), "{done}");
    // The eye asks for its pictures without a session, and its AI has one of its own.
    publish(3);
    get("", "X-Eyeline-Client: Eyeline Bar\r\n");
    board(|board| fill(board, OLD));
    let refused = acts(addr, "X-Eyeline-Session: eye-1\r\n", &row);
    assert!(refused.contains("STOPPED before step 1 of 2"), "{refused}");
}

fn asked_raw(addr: std::net::SocketAddr, path: &str, headers: &str) -> Vec<u8> {
    use std::io::{Read, Write};
    let mut stream = std::net::TcpStream::connect(addr).unwrap();
    stream.write_all(format!("GET {path} HTTP/1.1\r\n{TOKEN}{headers}\r\n").as_bytes()).unwrap();
    let mut reply = Vec::new();
    stream.read_to_end(&mut reply).unwrap();
    reply
}

#[test]
fn what_is_known_of_the_windows_takes_little_memory() {
    let scenes = Scenes::default();
    for number in 0..20 {
        let screen = ScreenGeom { x: 0, y: 0, width: 400, height: 400 };
        let frame = Frame { seq: 0, width: 400, height: 400, rgba: vec![255; 640_000], tiles: Arc::from([]), screen };
        scenes.show("ai", Of::Window { number, pid: 1 }, &frame);
        scenes.show("ai", Of::Window { number, pid: 1 }, &frame);
    }
    assert_eq!(lock(&scenes.0).known.len(), KEPT);
}

#[test]
fn what_a_shortcut_opens_may_take_its_time_before_something_is_typed_but_no_place_is_known_there() {
    let game = game();
    for (then, stops) in [(vec![key("5"), key("return")], false), (vec![entry(EMPTY[0], "5")], true)] {
        board(|board| (board.chosen, _) = ((9, 9), fill(board, OLD)));
        game.look();
        soon(450, |board| fill(board, NEW));
        let row = [vec![key("escape"), json!({"type": "wait", "ms": 700})], then].concat();
        match stops {
            true => game.stops(json!(row), 2, "STOPPED before step 3 of 3: "),
            false => assert_eq!(game.act(json!(row)).map_err(|e| e.message).unwrap().len(), 4),
        }
    }
}

/// The squares in which nothing stands.
fn free() -> Vec<(i32, i32)> {
    board(|board| (0..64).map(|i| (3 + i % 8, 2 + i / 8)).filter(|at| !board.holds.contains_key(at)).collect())
}

/// Wrong entries whose red comes so late, with something between any two of them.
fn wrong_ones(late: u64, between: Option<Value>) -> usize {
    let game = game();
    board(|board| (board.wrong, board.late) = ("9", Duration::from_millis(late)));
    game.look();
    let row = free().into_iter().take(8).flat_map(|at| [Some(entry(at, "9")), between.clone()]).flatten();
    let stop = game.act(row.collect()).unwrap_err();
    assert!(stop.look && stop.message.contains(": something red appeared"), "{}", stop.message);
    typed().len()
}

#[test]
fn red_that_comes_late_is_waited_for_once_and_after_that_as_long_as_it_takes() {
    for late in [60, 150, 400] {
        assert_eq!(wrong_ones(late, None), 1, "{late} ms");
    }
    let wait = |ms: u64| json!({"type": "wait", "ms": ms});
    assert_eq!(wrong_ones(100, Some(wait(250))), 1);
    // It comes even later, while the next step is waited for.
    assert_eq!(wrong_ones(600, Some(wait(300))), 1);
}

#[test]
fn red_that_comes_between_two_parts_of_a_script_belongs_to_the_step_before() {
    let game = game();
    board(|board| (board.wrong, board.late) = ("9", Duration::from_millis(600)));
    game.look();
    let part = |before| Care { before, more: true, ..Care::default() };
    game.act_so(json!([entry(EMPTY[0], "9")]), part(3)).unwrap();
    sleep(Duration::from_millis(300));
    game.stops_so(json!([entry(EMPTY[1], "8")]), part(4), 0, "STOPPED after step 4 of 5: something red appeared");
    assert_eq!(typed(), ["9"]);
}

#[test]
fn a_window_that_closes_while_it_is_waited_for_stops_nothing() {
    let moves = |board: &mut Board| board.waves = Some(Instant::now() + Duration::from_secs(5));
    let closes = |after: u64| {
        thread::spawn(move || {
            sleep(Duration::from_millis(after));
            change(|now| now.board = None);
        })
    };
    // Before the first step it looks different and still moves, and then it is gone.
    let first = game();
    first.look();
    board(|board| (fill(board, NEW), moves(board)));
    let closed = closes(300);
    assert_eq!(first.act(json!([entry(EMPTY[0], "7")])).map_err(|e| e.message).unwrap().len(), 1);
    closed.join().unwrap();
    drop(first);
    // A step makes a message open over a window that moves, and closes both.
    let second = game();
    second.look();
    change(|now| {
        now.next = Some(Box::new(move |now| {
            let board = now.board.as_mut().unwrap();
            (board.message, _) = (true, moves(board));
            closes(300);
        }));
    });
    let row = json!([step("click", (7, 8)), {"type": "wait", "ms": 1}, step("click", EMPTY[1])]);
    assert_eq!(second.act(row).map_err(|e| e.message).unwrap().len(), 3);
}

#[test]
fn a_row_of_keys_and_one_of_fields_by_name_are_watched_like_places() {
    let game = game();
    board(|board| (board.wrong, board.chosen) = ("9", (3, 5)));
    game.look();
    let row: Vec<_> = (0..6).flat_map(|_| [key("9"), key("right")]).collect();
    game.stops(json!(row), 1, "STOPPED after step 1 of 12: something red");
    assert_eq!(typed(), ["9"]);

    board(|board| (board.wrong, board.opens) = ("", Some("8")));
    game.look();
    let mut row = vec![step("click", (3, 8))];
    ["7", "8", "5", "4", "3"].iter().for_each(|text| row.extend([key(text), key("right")]));
    game.stops(json!(row), 4, "STOPPED after step 4 of 11: the window changed far beyond");
    assert_eq!(typed(), ["7", "8"]);
}

#[test]
fn a_message_ends_a_row_of_fields_that_are_named() {
    let game = game();
    let names = ["One", "Two", "Three", "Four", "Five"];
    let field = |(i, label): (usize, &&str)| {
        let frame = Rect { x: 120.0, y: 120.0 + 40.0 * i as f64, w: 200.0, h: 30.0 };
        let facts =
            Facts { role: "AXTextField".into(), label: label.to_string(), enabled: true, frame, ..Facts::default() };
        Part { pid: 2, inside: 1, facts, sets: &["AXFocused", "AXSelectedText", "AXValue"], ..Part::default() }
    };
    change(|now| now.parts.extend(names.iter().enumerate().map(field)));
    let row = || names.map(|name| json!({"type": "type", "name": name, "text": "12", "app": "Games"}));
    game.look();
    // The window is covered and not drawn anew, but the fields say what they hold.
    assert_eq!(game.act(json!(row())).map_err(|e| e.message).unwrap().len(), 5);
    let filled = || change(|now| now.parts.iter().filter(|part| part.facts.value.is_some()).count());
    change(|now| now.parts.iter_mut().for_each(|part| part.facts.value = None));
    game.look();
    soon(20, |board| board.message = true);
    let stop = game.act(json!(row())).unwrap_err();
    assert!(stop.look && filled() <= 1, "{} {}", filled(), stop.message);
}

#[test]
fn another_ai_with_many_windows_and_another_ai_of_the_eye_change_nothing() {
    let game = game();
    game.look();
    let (width, height) = (400, 400);
    let blank = |number| {
        let rgba = vec![255; 640_000];
        let frame = Frame { seq: 0, width, height, rgba, tiles: Arc::from([]), screen: WINDOW };
        game.input.shown("other", Of::Window { number, pid: 9 }, &frame);
    };
    (50..70).for_each(blank);
    let show = |who: &str| {
        let rgba = board(|board| board.picture(WINDOW, (width, height)));
        let now = Frame { seq: 0, width, height, rgba, tiles: Arc::from([]), screen: WINDOW };
        game.input.shown(who, Of::Window { number: NUMBER, pid: 2 }, &now);
    };
    show("eye-1");
    board(|board| fill(board, NEW));
    show("eye-2");
    for who in ["ai", "eye-1"] {
        let stop = act_with(who, Care::default(), &game.input, &game.hub, json!([entry(EMPTY[0], "7")])).unwrap_err();
        assert!(stop.look, "{who}: {}", stop.message);
    }
    assert_eq!(typed(), [""; 0]);
}

#[test]
fn a_window_that_is_named_is_known_from_its_own_picture_also_when_the_screen_was_shown_since() {
    let game = game();
    game.look();
    // On the screen another window covers it.
    let screen = ScreenGeom { x: 0, y: 0, width: 960, height: 540 };
    let covered = |i: usize| i / 640 % 16 < 9 && (i % 640 * 7 + i / 640 / 16 * 13) % 5 < 2;
    let rgba = (0..640 * 360).flat_map(|i| if covered(i) { [30, 30, 30, 255] } else { [255; 4] }).collect();
    game.input.shown("ai", Of::Screen, &Frame { seq: 0, width: 640, height: 360, rgba, tiles: Arc::from([]), screen });
    assert_eq!(game.act(json!([entry(EMPTY[0], "7")])).map_err(|e| e.message).unwrap().len(), 1);
}

#[test]
fn what_changes_while_the_owner_uses_the_mouse_is_seen_before_the_step_goes_out() {
    let game = game();
    game.look();
    change(|now| now.owner_busy = true);
    let owner = thread::spawn(|| {
        sleep(Duration::from_millis(120));
        board(|board| fill(board, NEW));
        sleep(Duration::from_millis(40));
        change(|now| now.owner_busy = false);
    });
    let mut one = entry(EMPTY[0], "7");
    one["mode"] = "mouse".into();
    game.stops(json!([one]), 0, "STOPPED before step 1 of 1: ");
    owner.join().unwrap();
    assert!(!change(|now| std::mem::take(&mut now.got)).iter().any(|got| got.contains("\"7\"")));
    // Nobody waits twice for it, and the step goes out once.
    game.look();
    change(|now| now.owner_busy = true);
    let owner = thread::spawn(|| {
        sleep(Duration::from_millis(100));
        change(|now| now.owner_busy = false);
    });
    assert_eq!(game.act(json!([one])).map_err(|e| e.message).unwrap().len(), 1);
    owner.join().unwrap();
    assert_eq!(change(|now| std::mem::take(&mut now.got)).iter().filter(|got| got.contains("\"7\"")).count(), 1);
}

#[test]
fn the_next_record_that_looks_alike_gets_no_entry_of_the_one_before() {
    let game = game();
    board(|board| fill(board, "1234....5678....90........"));
    game.look();
    board(|board| fill(board, "4321....8765....19........"));
    game.stops(json!([entry((5, 5), "7")]), 0, "STOPPED before step 1 of 1: ");
}

#[test]
fn what_changes_by_itself_again_and_again_stops_once() {
    let game = game();
    fn digits(i: usize) -> String {
        (0..40).map(|at| char::from(b'0' + ((at * 7 + i * 3 + at * i) % 10) as u8)).collect()
    }
    // Everything above the last two rows is worked out or written anew, and what was typed below it stays.
    fn change_above(board: &mut Board, i: usize) {
        let entries: Vec<_> = board.holds.clone().into_iter().filter(|((_, row), _)| *row > 7).collect();
        fill(board, &digits(i));
        board.holds.extend(entries);
    }
    board(|board| board.holds.clear());
    let mut stops = 0;
    for i in 0..6 {
        game.look();
        // A live chat above the field.
        board(|board| change_above(board, i));
        stops += usize::from(game.act(json!([entry((3 + i as i32, 8), "7")])).is_err());
    }
    assert_eq!(stops, 1);
    // Sums that are worked out anew after every entry.
    let sums = |i: usize| move |now: &mut Desktop| change_above(now.board.as_mut().unwrap(), i);
    let mut stops = 0;
    for i in 0..4 {
        game.look();
        change(|now| now.next = Some(Box::new(move |now| now.next = Some(Box::new(sums(i + 10))))));
        let row = json!([entry((3 + i as i32, 9), "7"), entry((7 + i as i32, 9), "8")]);
        stops += usize::from(game.act(row).is_err());
    }
    assert_eq!(stops, 1);
    // A board that was calm in between is no chat.
    board(|board| fill(board, OLD));
    game.look();
    board(|board| fill(board, NEW));
    assert!(game.act(json!([entry(EMPTY[0], "7")])).is_err());
    game.look();
    game.act(json!([entry(EMPTY[0], "7")])).unwrap();
    board(|board| fill(board, OLD));
    game.look();
    board(|board| fill(board, NEW));
    assert!(game.act(json!([entry(EMPTY[0], "7")])).is_err());
}

/// What happens to the board, so many milliseconds after a step.
type Later = (u64, fn(&mut Board));

/// How the last of these steps went, for whoever tells the owner that it is done.
fn told(steps: Value, then: Option<Later>) -> Result<How, String> {
    let game = game();
    game.look();
    if let Some((after, then)) = then {
        soon(after, then);
    }
    let last = steps.as_array().unwrap().iter().rposition(|step| step["type"] != "wait").unwrap();
    let did = game.act_so(steps, Care { tells: true, ..Care::default() }).map_err(|e| e.message)?;
    Ok(did[last].result)
}

#[test]
fn the_owner_is_told_that_it_is_done_only_for_what_the_last_step_did() {
    let click = || step("click", EMPTY[1]);
    // The window has changed by what was typed, and the click on "Save" has gone nowhere.
    assert_eq!(told(json!([entry(EMPTY[0], "5"), click()]), None), Ok(How::Sent));
    assert_eq!(told(json!([click()]), None), Ok(How::Sent), "a chosen square is only marked");
    // "Saved." appears, also a while later, or another page.
    assert_eq!(told(json!([click()]), Some((0, |board| board.message = true))), Ok(How::Done));
    assert_eq!(told(json!([click()]), Some((500, |board| board.message = true))), Ok(How::Done));
    assert_eq!(told(json!([click()]), Some((0, |board| fill(board, NEW)))), Ok(How::Done));
    assert_eq!(told(json!([entry(EMPTY[0], "5")]), None), Ok(How::Done));
    // What is typed is not what Return does with it.
    assert_eq!(told(json!([entry(EMPTY[0], "5"), key("return")]), None), Ok(How::Sent));
    assert_eq!(told(json!([click(), {"type": "wait", "ms": 50}]), None), Ok(How::Sent));
    let wrong = |board: &mut Board| board.wrong = "5";
    assert!(told(json!([entry(EMPTY[0], "5")]), Some((0, wrong))).unwrap_err().contains("something red"));
}

#[test]
fn rows_that_light_up_for_a_moment_are_no_reason_to_stop() {
    let row = || json!([entry(EMPTY[0], "7"), entry(EMPTY[1], "8"), entry(EMPTY[2], "9"), entry((4, 7), "7")]);
    let light = |board: &mut Board| board.marks = Some((4..8, Instant::now() + Duration::from_millis(1200)));
    let game = game();
    board(|board| board.table = true);
    game.look();
    soon(5, light);
    let began = Instant::now();
    assert_eq!(game.act(row()).map_err(|e| e.message).unwrap().len(), 4);
    assert!(began.elapsed() < Duration::from_millis(1200), "it goes on meanwhile: {:?}", began.elapsed());
    assert_eq!(typed(), ["7", "8", "9", "7"]);
}

#[test]
fn what_else_happens_while_rows_are_lit_still_stops() {
    let long = || Instant::now() + Duration::from_secs(5);
    let row = || json!([entry(EMPTY[0], "7"), entry(EMPTY[1], "8")]);
    type Later = Box<dyn FnOnce(&mut Board) + Send>;
    let cases: [(&str, Later); 3] = [
        ("a message opens", Box::new(|board| board.message = true)),
        ("other digits come", Box::new(|board| fill(board, NEW))),
        ("all of it goes", Box::new(|board| board.holds.clear())),
    ];
    for (what, happens) in cases {
        let game = game();
        board(|board| board.table = true);
        game.look();
        soon(5, move |board| {
            board.marks = Some((2..10, long()));
            happens(board);
        });
        let stop = game.act(row()).err().unwrap_or_else(|| panic!("{what}, and it went on"));
        assert!(stop.look && stop.did.len() == 1, "{what}: {}", stop.message);
        assert_eq!(typed(), ["7"], "{what}");
    }
}

#[test]
fn a_page_that_moves_for_longer_is_waited_for() {
    let game = game();
    game.look();
    soon(5, |board| board.waves = Some(Instant::now() + Duration::from_millis(1100)));
    let row = json!([entry(EMPTY[0], "7"), entry(EMPTY[1], "8"), entry(EMPTY[2], "9")]);
    assert_eq!(game.act(row).map_err(|e| e.message).unwrap().len(), 3);
    assert_eq!(typed(), ["7", "8", "9"]);
}

/// Rows far above the steps go out between the first step and the second one, which looks at them while nothing can be read
/// there. As soon as it has typed they are back, and these are the digits in them.
fn goes_out(back: fn(i32) -> i32) -> (Result<Vec<Outcome>, ActError>, Vec<String>) {
    let digit = |i: i32| char::from(b'2' + (i % 8) as u8).to_string();
    let game = game();
    let squares = (2..10).flat_map(|row| (2..12).map(move |column| (column, row)));
    board(|board| board.holds = squares.map(|(column, row)| ((column, row), digit(column * 3 + row))).collect());
    game.look();
    /// Each step is a click and a key.
    fn after(
        presses: usize,
        change: impl FnOnce(&mut Desktop) + Send + 'static,
    ) -> Box<dyn FnOnce(&mut Desktop) + Send> {
        if presses == 1 { Box::new(change) } else { Box::new(move |now| now.next = Some(after(presses - 1, change))) }
    }
    let returns = move |now: &mut Desktop| {
        let board = now.board.as_mut().unwrap();
        board.fades = None;
        let there = board.holds.iter_mut().filter(|((column, row), _)| (3..8).contains(column) && *row < 5);
        there.for_each(|((column, row), holds)| *holds = digit(back(column * 3 + row)));
    };
    change(|now| {
        now.next = Some(after(2, move |now| {
            thread::spawn(|| {
                sleep(Duration::from_millis(650));
                board(|board| board.fades = Some(([3, 2, 7, 4], Instant::now() + Duration::from_secs(9))));
            });
            now.next = Some(after(2, returns));
        }));
    });
    let done =
        game.act(json!([entry((3, 10), "7"), {"type": "wait", "ms": 700}, entry((5, 10), "8"), entry((7, 10), "9")]));
    (done, typed())
}

#[test]
fn rows_far_away_that_are_just_going_out_are_no_reason_to_stop() {
    let (stop, keys) = goes_out(|digit| digit + 3);
    let stop = stop.expect_err("something else stands there");
    assert!(stop.message.starts_with("STOPPED after step 3 of 4: the window changed far"), "{}", stop.message);
    assert_eq!(keys, ["7", "8"]);
    let (done, keys) = goes_out(|digit| digit);
    assert_eq!(done.map_err(|e| e.message).unwrap().len(), 4);
    assert_eq!(keys, ["7", "8", "9"]);
}

/// Something of the page at these squares, from the first column and row to the last.
fn on_page(role: &str, label: &str, [left, top, right, bottom]: [i32; 4]) -> Part {
    let points = |squares: i32| f64::from(squares * 40);
    let frame = Rect { x: points(left), y: points(top), w: points(right - left + 1), h: points(bottom - top + 1) };
    let facts = Facts { role: role.into(), label: label.into(), enabled: true, frame, ..Facts::default() };
    let sets: &[&str] = if role == "AXTextField" { &["AXFocused", "AXSelectedText", "AXValue"] } else { &[] };
    Part { pid: 2, inside: 1, facts, can: &["AXPress"], sets, ..Part::default() }
}

/// So many milliseconds after now something on the desktop changes.
type Turn = (u64, Box<dyn FnOnce(&mut Desktop) + Send>);

fn turns(changes: Vec<Turn>) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let began = Instant::now();
        for (after, f) in changes {
            sleep(Duration::from_millis(after).saturating_sub(began.elapsed()));
            change(f);
        }
    })
}

#[test]
fn what_changes_while_a_name_is_waited_for_stops_nothing_and_no_place_is_known_after_it() {
    let skip = || json!({"type": "click", "name": "Skip", "within": 2, "app": "Games"});
    let comes = |now: &mut Desktop| now.parts.push(on_page("AXButton", "Skip", [9, 9, 10, 9]));
    // Something red comes with it.
    let game = game();
    game.look();
    let turned = turns(vec![
        (
            250,
            Box::new(|now| {
                let board = now.board.as_mut().unwrap();
                board.wrong = "9";
                board.holds.insert((10, 8), "9".into());
            }),
        ),
        (500, Box::new(comes)),
    ]);
    assert_eq!(game.act(json!([key("escape"), skip()])).map_err(|e| e.message).unwrap().len(), 2);
    turned.join().unwrap();
    // The same if the two are parts of a script, whose steps are one row.
    change(|now| now.parts.truncate(4));
    board(|board| (board.wrong, _) = ("", fill(board, OLD)));
    game.look();
    let part = |before| Care { before, more: true, ..Care::default() };
    game.act_so(json!([entry(EMPTY[0], "5")]), part(0)).unwrap();
    let turned = turns(vec![
        (
            200,
            Box::new(|now| {
                let board = now.board.as_mut().unwrap();
                board.wrong = "9";
                board.holds.insert((10, 8), "9".into());
            }),
        ),
        (400, Box::new(comes)),
    ]);
    assert_eq!(game.act_so(json!([skip()]), part(1)).map_err(|e| e.message).unwrap().len(), 1);
    turned.join().unwrap();
    change(|now| now.parts.truncate(4));
    // It comes with another page, on which the AI knows no place.
    board(|board| (board.wrong, _) = ("", fill(board, OLD)));
    game.look();
    change(|now| now.got.clear());
    let turned = turns(vec![(250, Box::new(|now| fill(now.board.as_mut().unwrap(), NEW))), (500, Box::new(comes))]);
    let row = json!([step("click", EMPTY[0]), skip(), step("click", EMPTY[1])]);
    game.stops(row, 2, "STOPPED before step 3 of 3: the window no longer looks as in your last picture");
    assert_eq!(change(|now| now.got.last().cloned()).unwrap(), "Games got AXPress \"Skip\"");
    turned.join().unwrap();
    change(|now| now.parts.truncate(4));
    // The same with fields to fill in.
    board(|board| fill(board, OLD));
    game.look();
    let turned = turns(vec![
        (250, Box::new(|now| fill(now.board.as_mut().unwrap(), NEW))),
        (
            500,
            Box::new(|now| {
                now.parts.push(on_page("AXTextField", "Street", [3, 8, 8, 8]));
                now.parts.push(on_page("AXTextField", "Town", [3, 9, 8, 9]));
            }),
        ),
    ]);
    let row = json!([
        {"type": "type", "name": "Street", "text": "High Street", "within": 2, "app": "Games"},
        {"type": "type", "name": "Town", "text": "Anytown", "app": "Games"},
    ]);
    assert_eq!(game.act(row).map_err(|e| e.message).unwrap().len(), 2);
    turned.join().unwrap();
}

#[test]
fn an_entry_that_turns_red_while_a_name_is_waited_for_is_the_last_one() {
    let send = || json!({"type": "click", "name": "Send", "within": 2, "app": "Games"});
    let turned = || {
        turns(vec![
            (900, Box::new(|now: &mut Desktop| now.board.as_mut().unwrap().wrong = "7") as Box<_>),
            (1100, Box::new(|now: &mut Desktop| now.parts.push(on_page("AXButton", "Send", [9, 9, 10, 9])))),
        ])
    };
    let sent = || change(|now| std::mem::take(&mut now.got)).iter().any(|got| got.contains("Send"));
    // In one request, and as the parts of a script.
    let game = game();
    game.look();
    let turning = turned();
    let row = json!([entry(EMPTY[0], "7"), send(), key("escape")]);
    game.stops(row, 1, "STOPPED after step 1 of 3: something red appeared");
    turning.join().unwrap();
    assert!(!sent());
    change(|now| now.parts.truncate(4));
    board(|board| (board.wrong, _) = ("", fill(board, OLD)));
    game.look();
    let part = |before| Care { before, more: true, ..Care::default() };
    let turning = turned();
    game.act_so(json!([entry(EMPTY[0], "7")]), part(0)).unwrap();
    game.stops_so(json!([send()]), part(1), 0, "STOPPED after step 1 of 2: something red appeared");
    turning.join().unwrap();
    assert!(!sent());
}

#[test]
fn a_name_that_is_there_already_is_a_step_like_any_other() {
    // The button opens something, and its field is there already, at once or a moment later.
    for (task, after) in ["", "a"].into_iter().flat_map(|task| [None, Some(0), Some(1), Some(30)].map(|at| (task, at)))
    {
        let game = game();
        let field = || on_page("AXTextField", "To", [3, 8, 8, 8]);
        change(|now| {
            now.parts.extend(after.is_none().then(field));
            now.next = Some(Box::new(move |now| {
                fill(now.board.as_mut().unwrap(), NEW);
                if let Some(after) = after {
                    turns(vec![(after, Box::new(move |now| now.parts.push(field())))]);
                }
            }));
        });
        game.look();
        let row = json!([new_game(), {"type": "type", "name": "To", "text": "Kim", "within": 2, "app": "Games"}]);
        let asker = Asker {
            session: "ai".into(),
            task: Task { id: task.into(), ..Task::default() },
            waits: Arc::new(|| true),
            since: 0,
            care: Care::default(),
        };
        let did = game.input.act(&game.hub, crate::input::parse_items(&row).unwrap(), asker);
        assert_eq!(did.map_err(|e| e.message).map(|did| did.len()), Ok(2), "task {task:?}, {after:?} ms");
    }
}

#[test]
fn what_comes_between_the_first_look_for_a_name_and_the_second_was_waited_for_too() {
    let game = game();
    change(|now| {
        // Each look takes this app a quarter of a second.
        now.slow = Duration::from_millis(25);
        now.parts.extend((2..8).map(|column| on_page("AXButton", "Other", [column, 9, column, 9])));
        now.next = Some(Box::new(|now| {
            fill(now.board.as_mut().unwrap(), NEW);
            turns(vec![(460, Box::new(|now| now.parts.push(on_page("AXTextField", "To", [3, 8, 8, 8]))))]);
        }));
    });
    game.look();
    let row = json!([new_game(), {"type": "type", "name": "To", "text": "Kim", "within": 2, "app": "Games"}]);
    let did = game.act(row).map_err(|e| e.message);
    change(|now| now.slow = Duration::ZERO);
    assert_eq!(did.map(|did| did.len()), Ok(2));
}

#[test]
fn after_a_wait_nobody_knows_what_lies_at_a_place_so_the_ai_looks_first() {
    let words = |label: &str| on_page("AXStaticText", label, [2, 1, 11, 10]);
    let wait = json!({"type": "wait", "ms": 1500, "app": "Games"});
    // Many pages do not say what of them can be pressed, so also what the app calls mere words may delete or buy something.
    for comes in ["Now", "Delete everything", "Buy now"] {
        let game = game();
        change(|now| now.parts.push(words("One moment")));
        game.look();
        let turned = turns(vec![(
            250,
            Box::new(move |now| {
                fill(now.board.as_mut().unwrap(), NEW);
                now.parts.truncate(4);
                now.parts.push(words(comes));
            }),
        )]);
        // On the old board a 1 stands there, and on the new one a 4.
        let row = json!([wait, step("click", (3, 4))]);
        game.stops(row, 1, "STOPPED before step 2 of 2: the window no longer looks as in your last picture");
        assert_eq!(change(|now| std::mem::take(&mut now.got)), [""; 0], "{comes}");
        turned.join().unwrap();
    }
}

#[test]
fn the_owner_is_not_told_that_it_is_done_for_what_came_before_the_press() {
    for answers in [false, true] {
        let game = game();
        game.look();
        let turned = turns(vec![(
            300,
            Box::new(move |now| {
                fill(now.board.as_mut().unwrap(), NEW);
                now.parts.push(on_page("AXButton", "Skip", [9, 9, 10, 9]));
                if answers {
                    now.next = Some(Box::new(|now| fill(now.board.as_mut().unwrap(), OLD)));
                }
            }),
        )]);
        let care = Care { tells: true, ..Care::default() };
        let skip = json!([{"type": "click", "name": "Skip", "within": 2, "app": "Games"}]);
        let did = game.act_so(skip, care).map_err(|e| e.message).unwrap();
        assert_eq!(did[0].result, if answers { How::Done } else { How::Sent });
        turned.join().unwrap();
    }
}

type Happens = fn(&mut Board);

/// Squares without a digit, those in the row under the banner last.
const BANNER: std::ops::Range<i32> = 5..6;
const BESIDE_IT: [(i32, i32); 4] = [(4, 2), (5, 3), (5, 4), (4, 7)];
const BELOW_IT: [(i32, i32); 2] = [(4, 5), (6, 5)];

/// The AI sees a board on which a banner lies, and works its list out from that. When it comes back with it, this has happened.
fn after_a_banner(happens: impl FnOnce(&mut Board)) -> Game {
    let game = game();
    board(|board| board.banner = Some(BANNER));
    game.look();
    board(|board| {
        (board.banner, board.clock) = (None, 34);
        happens(board);
    });
    game
}

#[test]
fn a_banner_that_has_left_and_a_clock_that_runs_throw_no_list_away() {
    let row = || json!(BESIDE_IT.iter().chain(&BELOW_IT).map(|at| entry(*at, "7")).collect::<Vec<_>>());
    let game = after_a_banner(|_| {});
    assert_eq!(game.act(row()).map_err(|e| e.message).unwrap().len(), 6);
    assert_eq!(typed(), ["7"; 6]);
    drop(game);
    // The same if it leaves while the list goes on, and with a click and a key for each cell.
    let game = after_a_banner(|board| board.banner = Some(BANNER));
    soon(100, |board| board.banner = None);
    assert_eq!(game.act(row()).map_err(|e| e.message).unwrap().len(), 6);
    typed();
    drop(game);
    let game = after_a_banner(|_| {});
    let presses: Vec<_> = BESIDE_IT.iter().chain(&BELOW_IT).flat_map(|at| [step("click", *at), key("5")]).collect();
    assert_eq!(game.act(json!(presses)).map_err(|e| e.message).unwrap().len(), 12);
    assert_eq!(typed(), ["5"; 6]);
}

#[test]
fn what_lay_under_a_banner_gets_a_text_where_nothing_stands_and_nothing_else() {
    // An 8 stands there, so the whole list was worked out from a wrong guess.
    let game = after_a_banner(|_| {});
    let row = json!([entry(BESIDE_IT[0], "7"), entry(BESIDE_IT[1], "9"), entry((7, 5), "7")]);
    game.stops(row, 0, "STOPPED before step 1 of 3: the window no longer looks as in your last picture");
    assert_eq!(typed(), [""; 0]);
    drop(game);
    // Nobody knows what a click would press there. What comes before it is done.
    let game = after_a_banner(|_| {});
    let row = json!([entry(BESIDE_IT[0], "7"), entry(BESIDE_IT[1], "9"), step("click", BELOW_IT[0])]);
    game.stops(row, 2, "STOPPED before step 3 of 3: the window no longer looks as in your last picture");
    assert_eq!(typed(), ["7", "9"]);
    // Also when the next request comes without a new picture.
    game.stops(json!([step("click", BELOW_IT[1])]), 0, "STOPPED before step 1 of 1: ");
    game.look();
    assert_eq!(game.act(json!([step("click", BELOW_IT[1])])).map_err(|e| e.message).unwrap().len(), 1);
}

#[test]
fn a_banner_that_has_left_hides_nothing_else_that_happened() {
    let row = || json!([entry(BESIDE_IT[0], "7"), entry(BESIDE_IT[1], "8")]);
    let cases: [(&str, Happens); 5] = [
        ("another board", |board| fill(board, NEW)),
        ("a message", |board| board.message = true),
        ("the board has moved", |board| {
            board.holds = std::mem::take(&mut board.holds).into_iter().map(|((x, y), one)| ((x, y + 1), one)).collect();
        }),
        ("another banner in its place", |board| (board.banner, board.message) = (Some(3..6), true)),
        ("the next cell is taken", |board| _ = board.holds.insert(BESIDE_IT[1], "4".into())),
    ];
    for (what, happens) in cases {
        let game = after_a_banner(happens);
        let stop = game.act(row()).err().unwrap_or_else(|| panic!("{what}, and it went on"));
        assert!(stop.message.starts_with("STOPPED before step"), "{what}: {}", stop.message);
        assert!(!typed().contains(&"8".to_string()), "{what}");
    }
    // One that has come covers what the list goes to.
    let game = game();
    game.look();
    board(|board| board.banner = Some(2..5));
    game.stops(row(), 0, "STOPPED before step 1 of 2: ");
}

/// Half of a board is done: a box of it turns, and in the corner a face and scraps of paper come and go.
fn cheers(board: &mut Board) {
    (board.cheers, board.turns) = (Some(Instant::now()), Some(([3, 5, 5, 7], Instant::now())));
}

#[test]
fn a_page_that_cheers_does_not_say_that_the_entry_was_wrong() {
    // In a cell of the box itself, beside it, and in the corner that is closest to the scraps.
    let row = [(4, 5), (4, 2), (5, 3), (10, 3), (5, 4), (4, 7), (3, 7), (7, 8), (6, 5)];
    for after in [1, 60, 150] {
        let game = game();
        game.look();
        soon(after, cheers);
        let done = game.act(json!(row.map(|at| entry(at, "7"))));
        assert_eq!(done.map_err(|e| e.message).unwrap().len(), 9, "{after} ms");
        assert_eq!(typed(), ["7"; 9], "{after} ms");
    }
}

#[test]
fn a_mistake_is_seen_also_while_the_page_cheers() {
    let red = [217, 48, 37];
    let cases: [(&str, Happens); 4] = [
        ("the digit", |board| board.wrong = "9"),
        ("its cell", |board| (board.wrong, board.red_cells) = ("9", Some([229, 92, 108]))),
        ("its cell, pale", |board| (board.wrong, board.red_cells) = ("9", Some([247, 207, 214]))),
        ("the digit, late", |board| (board.wrong, board.late) = ("9", Duration::from_millis(100))),
    ];
    for (cheer, (what, happens)) in [false, true].into_iter().flat_map(|cheer| cases.map(|case| (cheer, case))) {
        let game = game();
        board(happens);
        game.look();
        if cheer {
            soon(1, cheers);
        }
        let row = free().into_iter().take(16).enumerate();
        let row: Vec<_> = row.map(|(i, at)| entry(at, if i == 1 { "9" } else { "7" })).collect();
        let stop = game.act(json!(row)).err().unwrap_or_else(|| panic!("{what}, and it went on"));
        // One that comes late is seen at one of the next steps.
        let most = if board(|board| board.late.is_zero()) { 2 } else { 2 + LATELY };
        assert!(stop.message.contains("something red") && stop.did.len() <= most, "{what}: {}", stop.message);
        assert_eq!(typed().len(), stop.did.len(), "{what}");
    }
    // "Mistakes 1/3" in the corner, and a message right below the cell.
    for at in [(350, 60), (150, 122)] {
        let game = game();
        game.look();
        soon(80, move |board| board.note = Some((at, red)));
        let row = json!([entry(EMPTY[0], "7"), entry(EMPTY[2], "7")]);
        game.stops(row, 1, "STOPPED after step 1 of 2: something red appeared");
    }
}

#[test]
fn red_that_goes_away_again_or_is_only_a_badge_stops_nothing() {
    let row = || json!([entry(EMPTY[0], "7"), entry(EMPTY[1], "8"), entry(EMPTY[2], "9")]);
    // The digit itself lights up for a moment, and words in the corner do.
    let flashes: [(Happens, Happens); 2] = [
        (|board| board.wrong = "7", |board| board.wrong = ""),
        (|board| board.note = Some(((350, 60), [217, 48, 37])), |board| board.note = None),
    ];
    for (comes, goes) in flashes {
        let game = game();
        game.look();
        soon(20, move |now| {
            comes(now);
            thread::spawn(move || {
                sleep(Duration::from_millis(200));
                board(goes);
            });
        });
        assert_eq!(game.act(row()).map_err(|e| e.message).unwrap().len(), 3);
        assert_eq!(typed(), ["7", "8", "9"]);
    }
    // Far away a single red digit comes and stays, such as the number of new messages.
    let game = game();
    board(|board| board.wrong = "4");
    game.look();
    soon(20, |board| _ = board.holds.insert((11, 10), "4".into()));
    assert_eq!(game.act(row()).map_err(|e| e.message).unwrap().len(), 3);
}

#[test]
fn a_hint_far_from_the_list_does_not_end_it_and_one_on_its_way_does() {
    let row = || json!([entry(EMPTY[0], "7"), entry(EMPTY[1], "8"), entry(EMPTY[2], "9")]);
    let game = game();
    game.look();
    soon(20, |board| board.banner = Some(7..10));
    assert_eq!(game.act(row()).map_err(|e| e.message).unwrap().len(), 3);
    typed();
    board(|board| (board.banner, _) = (None, fill(board, OLD)));
    game.look();
    soon(20, |board| board.banner = Some(3..6));
    let stop = game.act(row()).unwrap_err();
    assert!(stop.look && stop.did.len() == 1, "{}", stop.message);
    assert_eq!(typed(), ["7"]);
}

#[test]
fn a_red_frame_that_goes_along_with_the_chosen_cell_is_no_mistake() {
    let game = game();
    let red = [217, 48, 37];
    board(|board| (board.ring, board.chosen) = (Some(red), (3, 7)));
    board(|board| board.holds.retain(|(_, row), _| *row != 7));
    game.look();
    // It comes back to the cell beside one that was filled in before.
    let row = [(3, 7), (9, 3), (4, 7), (9, 6), (5, 7), (3, 2), (6, 7)].map(|at| entry(at, "5"));
    assert_eq!(game.act(json!(row)).map_err(|e| e.message).unwrap().len(), 7);
    assert_eq!(typed(), ["5"; 7]);
}

#[test]
fn a_hint_that_lay_there_when_the_picture_was_taken_may_be_gone_when_the_list_comes() {
    let game = game();
    let row = || json!([entry(EMPTY[0], "7"), entry(EMPTY[1], "8")]);
    let text = |board: &mut Board, holds: &str| {
        (6..8).flat_map(|row| (5..11).map(move |column| (column, row))).zip(holds.chars()).for_each(|(at, digit)| {
            board.holds.insert(at, digit.to_string());
        });
    };
    board(|board| text(board, "123456789123"));
    game.look();
    let known = board(|board| board.holds.clone());
    sleep(SOON);
    // White as the page, with other words, so it is not seen that it lay on top.
    board(|board| text(board, "777188844456"));
    game.look();
    board(|board| board.holds = known);
    assert_eq!(game.act(row()).map_err(|e| e.message).unwrap().len(), 2);
    // Something else that stands there afterwards is the next record. Two pictures right after each other are of a page that
    // moves, and there it would not be told.
    sleep(SOON);
    board(|board| {
        fill(board, OLD);
        text(board, "777188844456");
    });
    game.look();
    typed();
    board(|board| text(board, "381294675318"));
    game.stops(row(), 0, "STOPPED before step 1 of 2: ");
    assert_eq!(typed(), [""; 0]);
}

#[test]
fn a_picture_of_a_page_that_still_plays_after_the_last_step_throws_the_next_list_away_no_more() {
    let box_of_nine = |board: &mut Board| board.turns = Some(([3, 5, 5, 7], Instant::now()));
    let row = || json!([entry((3, 5), "7"), entry((4, 5), "8"), entry((6, 6), "9")]);
    let game = game();
    game.look();
    sleep(SOON);
    soon(1, box_of_nine);
    game.act(json!([entry((5, 5), "7"), entry((4, 7), "8")])).unwrap();
    sleep(Duration::from_millis(100));
    game.look();
    sleep(Duration::from_millis(1500));
    assert_eq!(game.act(row()).map_err(|e| e.message).unwrap().len(), 3);
    // Another board after that is no game that the page has played.
    board(|board| fill(board, OLD));
    game.look();
    soon(1, box_of_nine);
    game.act(json!([entry((5, 5), "7"), entry((4, 7), "8")])).unwrap();
    sleep(Duration::from_millis(100));
    game.look();
    board(|board| (board.turns, _) = (None, fill(board, NEW)));
    typed();
    game.stops(row(), 0, "STOPPED before step 1 of 3: ");
    assert_eq!(typed(), [""; 0]);
}

type Boxes = &'static [([i32; 4], [u8; 3], bool)];

/// A dark message over a large part of the board, with some words.
const MESSAGE: Boxes = &[([104, 130, 460, 330], [45, 45, 52], false), ([130, 146, 420, 158], [240; 3], true)];
const PAPER: Boxes = &[([80, 40, 480, 440], [255; 3], false), ([100, 60, 460, 120], [52, 72, 97], true)];
const FIELD: Boxes = &[([140, 204, 400, 238], [150, 150, 160], false), ([141, 205, 399, 237], [45, 45, 52], false)];
const PALE_FIELD: Boxes = &[([140, 204, 400, 238], [95, 95, 105], false)];

#[test]
fn what_was_meant_for_a_message_that_has_closed_does_not_go_to_the_page_below() {
    // The page goes on evenly below it, and a field was there or what lies there is no cell.
    let cases: [(&str, Boxes, Boxes); 3] =
        [("a field", &[], FIELD), ("a field without a frame", &[], PALE_FIELD), ("a page without cells", PAPER, &[])];
    for (what, page, field) in cases {
        let game = game();
        board(|board| board.over = [page, MESSAGE, field].concat());
        game.look();
        board(|board| board.over = page.to_vec());
        for step in [entry((6, 5), "7"), step("click", (6, 5))] {
            let stop = game.act(json!([step])).err().unwrap_or_else(|| panic!("{what}, and it went on"));
            assert!(stop.message.starts_with("STOPPED before step 1 of 1: "), "{what}: {}", stop.message);
        }
        assert_eq!(typed(), [""; 0], "{what}");
    }
}

#[test]
fn what_opened_after_the_last_step_and_has_closed_since_gets_nothing() {
    let menu = |board: &mut Board| (board.chosen, board.list) = ((4, 2), true);
    let panel = |board: &mut Board| fill(board, "..3.2.6.9..3.5..1..18.64.....7.5..4.1..3...9.8.2.1..3.7.4.6..");
    // An item of the menu, a text there, and a button that stands in both panels.
    let cases: [(&str, Happens, Value); 3] = [
        ("an item", menu, step("click", (6, 4))),
        ("a text", menu, entry((5, 4), "7")),
        ("a button beside another panel", panel, step("click", (4, 2))),
    ];
    for (what, opens, then) in cases {
        let game = game();
        game.look();
        sleep(SOON);
        game.act(json!([step("click", (4, 3)), step("click", (4, 2))])).map_err(|e| e.message).unwrap();
        let was = board(|board| board.holds.clone());
        board(opens);
        game.look();
        board(|board| (board.list, board.holds) = (false, was));
        let stop = game.act(json!([then])).err().unwrap_or_else(|| panic!("{what}, and it went on"));
        assert!(stop.message.starts_with("STOPPED before step 1 of 1: "), "{what}: {}", stop.message);
        assert_eq!(typed(), [""; 0], "{what}");
    }
}

#[test]
fn nothing_is_dragged_to_where_a_banner_lay_and_every_empty_cell_below_it_gets_its_text() {
    let game = after_a_banner(|_| {});
    let drag = json!({"type": "drag", "from": [100, 60], "to": [100, 180], "window": NUMBER, "app": "Games"});
    game.stops(json!([drag]), 0, "STOPPED before step 1 of 1: ");
    drop(game);
    // Each entry marks another column, and what is known of the row changes with it.
    for (row, chosen) in [(2, (9, 9)), (5, (3, 2)), (8, (7, 8))] {
        let game = self::game();
        board(|board| (board.chosen, board.banner) = (chosen, Some(row..row + 1)));
        game.look();
        board(|board| board.banner = None);
        let below: Vec<_> = free().into_iter().filter(|at| at.1 == row).map(|at| entry(at, "6")).collect();
        assert_eq!(game.act(json!(below)).map_err(|e| e.message).unwrap().len(), below.len(), "{row}");
    }
}

#[test]
fn a_row_that_is_marked_no_longer_can_be_pressed_as_before() {
    let marked = |row: i32| Some((row..row + 1, Instant::now() + Duration::from_secs(60)));
    for now in [None, Some(7)] {
        let game = game();
        board(|board| board.marks = marked(4));
        game.look();
        board(|board| board.marks = now.and_then(marked));
        let row = json!([step("click", (4, 2)), step("click", (3, 4)), step("click", (5, 4))]);
        assert_eq!(game.act(row).map_err(|e| e.message).unwrap().len(), 3);
    }
}

#[test]
fn what_opens_after_a_press_may_be_its_answer_and_red_ground_is_no_hint() {
    let message = |ground: [u8; 3], ink: [u8; 3]| {
        vec![
            ([190, 316, 476, 436], [120, 120, 130], false),
            ([192, 318, 474, 434], ground, false),
            ([204, 330, 460, 420], ink, true),
        ]
    };
    let (white, red) = (message([255; 3], [30; 3]), message([211, 47, 47], [255; 3]));
    for (first, opens, goes_on) in [
        (entry((4, 2), "7"), &white, true),
        (step("click", (4, 2)), &white, false),
        (entry((4, 2), "7"), &red, false),
        (step("click", (4, 2)), &red, false),
    ] {
        let game = game();
        board(|board| board.holds.retain(|(_, row), _| *row < 8));
        game.look();
        let opens = opens.clone();
        soon(5, move |board| board.over = opens);
        let row = json!([first, entry((5, 3), "8"), entry((5, 4), "9")]);
        match goes_on {
            true => assert_eq!(game.act(row).map_err(|e| e.message).unwrap().len(), 3),
            false => game.stops(row, 1, "STOPPED after step 1 of 3: the window changed far beyond that step"),
        }
    }
}

/// A bar over the board, as pages show one for what is chosen, and a hint far below it.
const BAR_ABOVE: Boxes = &[([120, 58, 440, 78], [49, 90, 180], false), ([130, 62, 420, 76], [255; 3], true)];
const HINT_BELOW: Boxes = &[([120, 400, 440, 420], [49, 90, 180], false), ([130, 404, 420, 418], [255; 3], true)];

/// How the key went that came after a click on a digit. The click brings the bar about so many milliseconds later, and the key
/// does this.
fn key_after_a_click(key_: &str, bar_after: u64, claims: bool, does: Option<Happens>) -> How {
    let game = game();
    game.look();
    change(|now| {
        now.next = Some(Box::new(move |now| {
            thread::spawn(move || {
                sleep(Duration::from_millis(bar_after));
                board(|board| board.over = BAR_ABOVE.to_vec());
            });
            now.next = does.map(|does| -> Box<dyn FnOnce(&mut Desktop) + Send> {
                Box::new(move |_| {
                    thread::spawn(move || {
                        sleep(Duration::from_millis(80));
                        board(does);
                    });
                })
            });
        }));
    });
    let care = Care { tells: true, claims, ..Care::default() };
    game.act_so(json!([step("click", (5, 2)), key(key_)]), care).map_err(|e| e.message).unwrap()[1].result
}

#[test]
fn what_the_click_before_a_key_brought_about_does_not_say_that_the_key_has_worked() {
    for after in [0, 60, 200] {
        for claims in [false, true] {
            let how = key_after_a_click("backspace", after, claims, None);
            assert_eq!(how, How::Sent, "the bar came after {after} ms, claims: {claims}");
        }
    }
    let gone: Happens = |board| _ = board.holds.remove(&(5, 2));
    assert_eq!(key_after_a_click("backspace", 30, false, Some(gone)), How::Done);
    assert_eq!(key_after_a_click("backspace", 30, true, Some(gone)), How::Done);
}

#[test]
fn what_is_deleted_sent_or_saved_has_to_be_seen_where_it_was() {
    // "You cannot delete this." comes up somewhere, and what was chosen still stands there.
    let hint: Happens = |board| board.over = HINT_BELOW.to_vec();
    assert_eq!(key_after_a_click("backspace", 0, true, Some(hint)), How::Sent);
    assert_eq!(key_after_a_click("backspace", 0, false, Some(hint)), How::Done);
    let told = |steps: Value, does: Happens| {
        let game = game();
        game.look();
        soon(20, does);
        let care = Care { tells: true, claims: true, ..Care::default() };
        game.act_so(steps, care).map_err(|e| e.message).unwrap().last().unwrap().result
    };
    // The button goes with what it was for, stays there, or asks first while the page goes dark.
    let press = || json!([step("click", (5, 2))]);
    assert_eq!(told(press(), |board| _ = board.holds.remove(&(5, 2))), How::Done);
    assert_eq!(told(press(), hint), How::Sent);
    // A message leaves its field when it is sent.
    let sends = || json!([entry(EMPTY[0], "5"), key("return")]);
    let sent = |leaves: bool| {
        let game = game();
        game.look();
        change(|now| {
            now.next = Some(Box::new(move |now| {
                now.next = Some(Box::new(move |now| {
                    now.next = Some(Box::new(move |now| {
                        let board = now.board.as_mut().unwrap();
                        board.over = HINT_BELOW.to_vec();
                        if leaves {
                            board.holds.remove(&EMPTY[0]);
                        }
                    }));
                }));
            }));
        });
        let care = Care { tells: true, claims: true, ..Care::default() };
        game.act_so(sends(), care).map_err(|e| e.message).unwrap()[1].result
    };
    assert_eq!((sent(true), sent(false)), (How::Done, How::Sent));
}

#[test]
fn a_clock_that_runs_says_nothing_about_a_press() {
    let game = game();
    board(|board| board.clock = 1111);
    game.look();
    board(|board| board.clock = 2222);
    soon(30, |board| board.clock = 3333);
    let care = Care { tells: true, ..Care::default() };
    let did = game.act_so(json!([step("click", EMPTY[1])]), care).map_err(|e| e.message).unwrap();
    assert_eq!(did[0].result, How::Sent);
}

/// A column at the right with other words in it, as a page tells of what is chosen.
fn beside(board: &mut Board, by: i32) {
    for (column, row) in (5..9).flat_map(|row| (9..12).map(move |column| (column, row))) {
        board.holds.insert((column, row), ((column * 3 + row * 7 + by) % 10).to_string());
    }
}

#[test]
fn what_goes_from_a_column_beside_the_list_after_an_own_step_throws_no_press_away() {
    let digits = |board: &mut Board| {
        let squares = (2..10).flat_map(|row| (2..12).map(move |column| (column, row)));
        board.holds = squares.map(|at| (at, ((at.0 * 7 + at.1 * 3) % 10).to_string())).collect();
        beside(board, 1);
    };
    let empties: Happens = |board| board.holds.retain(|(column, row), _| *column < 9 || !(5..9).contains(row));
    let tells_of_another: Happens = |board| beside(board, 4);
    let asks: Happens = |board| board.over = vec![([366, 204, 476, 356], [52, 72, 97], true)];
    let press = |at| json!([step("click", at)]);
    // The picture is taken while the column still tells of what has just been deleted. What has become of that when the AI comes
    // back with its press, where that goes, and whether it goes out.
    for (what, then, at, goes_out) in [
        ("it is empty", empties, (3, 5), true),
        ("it is empty, right beside the press", empties, (8, 5), false),
        ("the next record stands there", tells_of_another, (3, 5), false),
        ("a question stands there", asks, (3, 5), false),
    ] {
        let game = game();
        board(digits);
        game.look();
        sleep(SOON);
        game.act(json!([step("click", (4, 2)), step("click", (3, 3))])).map_err(|e| e.message).unwrap();
        board(|board| beside(board, 3));
        game.look();
        board(then);
        let went = game.act(press(at)).map_err(|e| e.message);
        assert_eq!(went.is_ok(), goes_out, "{what}: {went:?}");
    }
    // Where nothing stood a question has come, and what has gone while the AI did nothing somebody else has taken away.
    let game = game();
    board(|board| (digits(board), empties(board)));
    game.look();
    sleep(SOON);
    game.act(json!([step("click", (4, 2)), step("click", (3, 3))])).map_err(|e| e.message).unwrap();
    game.look();
    board(asks);
    game.stops(press((3, 5)), 0, "STOPPED before step 1 of 1: ");
    drop(game);
    let game = self::game();
    board(digits);
    game.look();
    sleep(SOON);
    board(|board| beside(board, 3));
    game.look();
    board(empties);
    game.stops(press((3, 5)), 0, "STOPPED before step 1 of 1: ");
}

/// A menu, or a question, beside the square (5, 2), white as the page or not.
const MENU: [Boxes; 2] = [
    &[([246, 126, 356, 236], [255; 3], false), ([250, 132, 350, 232], [52, 72, 97], true)],
    &[([246, 126, 356, 236], [70, 90, 120], false), ([250, 132, 350, 232], [255; 3], true)],
];

/// What stands at the lower edge for a while, as large as pages show it.
const TOLD_BELOW: Boxes = &[([120, 384, 440, 432], [49, 60, 80], false), ([140, 402, 230, 412], [255; 3], true)];
/// A question that leaves the page around it as light as before.
const ASKS: Boxes = &[([130, 250, 370, 390], [226, 232, 240], false), ([140, 260, 360, 380], [52, 72, 97], true)];

/// What is said of this step if this comes of it so many milliseconds later.
fn told_of(game: &Game, last: Value, after: u64, does: Happens) -> How {
    soon(after, does);
    let care = Care { tells: true, claims: true, ..Care::default() };
    game.act_so(json!([last]), care).map_err(|e| e.message).unwrap()[0].result
}

#[test]
fn a_menu_that_closes_does_not_say_that_the_thing_is_deleted() {
    fn takes(board: &mut Board) {
        board.over.clear();
        board.holds.remove(&(5, 2));
    }
    for (menu, chooses) in MENU.into_iter().flat_map(|menu| [(menu, false), (menu, true)]) {
        let deletes = |after, does: Happens| {
            let game = game();
            board(|board| board.chosen = (10, 2));
            game.look();
            if chooses {
                game.act(json!([step("click", (5, 2))])).map_err(|e| e.message).unwrap();
            }
            board(|board| board.over = menu.to_vec());
            game.look();
            told_of(&game, step("click", (6, 4)), after, does)
        };
        assert_eq!(deletes(20, |board| board.over.clear()), How::Sent, "it only closes, {chooses}");
        assert_eq!(deletes(20, |board| board.over = TOLD_BELOW.to_vec()), How::Sent, "it is refused, {chooses}");
        assert_eq!(deletes(20, |board| board.over = ASKS.to_vec()), How::Sent, "it is asked first, {chooses}");
        assert_eq!(deletes(20, takes), How::Done, "it has gone, {chooses}");
        assert_eq!(
            deletes(400, |board| (takes(board), board.over = TOLD_BELOW.to_vec()).1),
            How::Done,
            "and says so, {chooses}"
        );
    }
}

#[test]
fn a_button_with_another_name_and_another_page_do_not_say_that_it_is_done() {
    const BUTTON: Boxes = &[([120, 58, 200, 78], [49, 90, 180], false), ([126, 62, 190, 76], [255; 3], true)];
    let press = || {
        let mut press = step("click", (3, 1));
        (press["x"], press["y"]) = (78.into(), 28.into());
        press
    };
    let told = |does: Happens| {
        let game = game();
        board(|board| board.over = BUTTON.to_vec());
        game.look();
        told_of(&game, press(), 20, does)
    };
    // "Sure?" and "Press again to delete it".
    let shorter: Happens = |board| board.over[1].0 = [140, 62, 170, 76];
    let longer: Happens =
        |board| board.over = vec![([120, 58, 300, 78], [49, 90, 180], false), ([131, 60, 290, 74], [255; 3], true)];
    // "Thank you", or "Your card was declined".
    let another: Happens = |board| {
        board.over.clear();
        fill(board, NEW);
        board.holds.retain(|(column, _), _| *column < 8);
        board.holds.iter_mut().for_each(|(at, digit)| *digit = ((at.0 * 7 + at.1 * 3 + 1) % 10).to_string());
    };
    assert_eq!([told(shorter), told(longer), told(another)], [How::Sent; 3]);
    let goes: Happens = |board| board.over.clear();
    assert_eq!(told(goes), How::Done);
}

#[test]
fn a_text_that_was_sent_with_its_last_key_has_to_stand_somewhere() {
    let sent = |does: Happens| {
        let game = game();
        game.look();
        // It is written and sent, or nobody has taken it.
        board(|board| board.deaf = true);
        change(|now| {
            now.next = Some(Box::new(move |now| {
                now.next = Some(Box::new(move |now| does(now.board.as_mut().unwrap())));
            }));
        });
        let care = Care { tells: true, claims: true, ..Care::default() };
        game.act_so(json!([entry(EMPTY[0], "hello\n")]), care).map_err(|e| e.message).unwrap()[0].result
    };
    assert_eq!(sent(|board| board.over = TOLD_BELOW.to_vec()), How::Sent, "only a hint has come");
    assert_eq!(sent(|board| board.over = vec![([300, 330, 440, 380], [52, 72, 97], true)]), How::Done);
}

#[test]
fn a_key_that_deletes_what_an_earlier_press_has_chosen_is_proved_there() {
    let deleted = |does: Happens| {
        let game = game();
        game.look();
        game.act(json!([step("click", (5, 2))])).map_err(|e| e.message).unwrap();
        board(|board| board.over = BAR_ABOVE.to_vec());
        game.look();
        told_of(&game, key("backspace"), 100, does)
    };
    assert_eq!(deleted(|board| (board.over.clear(), board.holds.remove(&(5, 2))).0), How::Done);
    assert_eq!(deleted(|board| board.over.clear()), How::Sent, "it is only no longer chosen");
}

#[test]
fn done_is_not_said_of_a_button_that_deletes_or_sends_before_it_is_seen() {
    let told = |label: &str, does: Happens| {
        let game = game();
        change(|now| now.parts[3].facts.label = label.into());
        game.look();
        soon(20, does);
        let care = Care { tells: true, ..Care::default() };
        let press = json!([{"type": "click", "name": label, "app": "Games"}]);
        game.act_so(press, care).map_err(|e| e.message).unwrap()[0].result
    };
    let refuses: Happens = |board| board.over = TOLD_BELOW.to_vec();
    assert_eq!(["Delete", "Move to trash", "Send now", "Save score"].map(|label| told(label, refuses)), [How::Sent; 4]);
    assert_eq!(["New game", "Sender", "Postpone"].map(|label| told(label, refuses)), [How::Done; 3]);
}

#[test]
fn a_button_that_stays_is_proved_by_what_was_chosen_or_written_before() {
    let game = || {
        let game = game();
        change(|now| now.parts[3].facts.label = "Delete".into());
        game.look();
        game
    };
    let press = || json!({"type": "click", "name": "Delete", "app": "Games"});
    let chosen = |does: Happens| {
        let game = game();
        game.act(json!([step("click", (5, 2))])).map_err(|e| e.message).unwrap();
        game.look();
        told_of(&game, press(), 100, does)
    };
    assert_eq!(chosen(|board| _ = board.holds.remove(&(5, 2))), How::Done);
    assert_eq!(chosen(|board| board.over = TOLD_BELOW.to_vec()), How::Sent);
    // A question over it, and a page that goes dark.
    assert_eq!(
        chosen(|board| board.over =
            vec![([130, 70, 370, 210], [226, 232, 240], false), ([140, 80, 360, 200], [52, 72, 97], true)]),
        How::Sent
    );
    let written = |does: Happens| {
        let game = game();
        change(|now| {
            now.next = Some(Box::new(move |now| {
                now.next =
                    Some(Box::new(move |now| now.next = Some(Box::new(move |now| does(now.board.as_mut().unwrap())))));
            }))
        });
        let care = Care { tells: true, claims: true, ..Care::default() };
        game.act_so(json!([entry(EMPTY[0], "5"), press()]), care).map_err(|e| e.message).unwrap()[1].result
    };
    assert_eq!(written(|board| _ = board.holds.remove(&EMPTY[0])), How::Done);
    assert_eq!(written(|board| board.over = TOLD_BELOW.to_vec()), How::Sent);
}

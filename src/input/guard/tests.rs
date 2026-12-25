//! A board, as a page draws one, on which steps go wrong in every way that costs an owner their game.

use super::*;
use crate::hub::Hub;
use crate::input::driver::{Board, DESKTOP, Desktop, desktop};
use crate::input::tests::{TOKEN, act_with, acts, published_frame, served};
use crate::input::{ActError, By, How, Input, Outcome};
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

    fn act_so(&self, steps: Value, care: Care) -> Result<Vec<Outcome>, ActError> {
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
        change(|now| now.next = Some(Box::new(|now| now.board.as_mut().unwrap().wrong = "8")));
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
    let sent = Outcome { by: By::Background, result: How::Sent };
    assert_eq!(game.act(row()).unwrap(), [sent; 3]);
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

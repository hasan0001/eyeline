//! The same board, which becomes ready in many ways.

use super::*;
use crate::input::driver::Desktop;
use crate::input::guard::Care;
use crate::input::guard::tests::{EMPTY, NEW, NUMBER, OLD, change, entry, fill, game, key};
use serde_json::{Value, json};
use std::thread::{self, sleep};

/// So many milliseconds after the step something on the desktop changes.
type Turn = (u64, fn(&mut Desktop));

/// The whole time of the wait.
const WHOLE: std::ops::Range<u128> = 1500..1850;

/// How long a wait of 1.5 seconds takes after this step, with these changes. `first` is how it looks before.
fn waits_so(first: fn(&mut Desktop), step: Value, changes: &[Turn]) -> u128 {
    let game = game();
    change(first);
    game.look();
    let changes = changes.to_vec();
    let begin = move || {
        thread::spawn(move || {
            let began = Instant::now();
            for (after, f) in changes {
                sleep(Duration::from_millis(after).saturating_sub(began.elapsed()));
                change(f);
            }
        });
    };
    // Nothing is sent to an app that is only opened.
    let is_sent = !step["type"].as_str().unwrap().starts_with("open");
    match is_sent {
        true => change(|now| now.next = Some(Box::new(move |_| begin()))),
        false => begin(),
    }
    let began = Instant::now();
    assert_eq!(game.act(json!([step, {"type": "wait", "ms": 1500}])).map_err(|e| e.message).unwrap().len(), 2);
    began.elapsed().as_millis()
}

fn waits(step: Value, changes: &[Turn]) -> u128 {
    waits_so(|_| {}, step, changes)
}

fn shows(now: &mut Desktop, digits: &str) {
    fill(now.board.as_mut().unwrap(), digits);
}

fn new(now: &mut Desktop) {
    shows(now, NEW);
}

fn empty(now: &mut Desktop) {
    shows(now, "");
}

#[test]
fn a_wait_is_over_as_soon_as_the_window_has_changed_and_rests() {
    let took = waits(key("escape"), &[(200, new)]);
    assert!((430..1000).contains(&took), "it changes once: {took} ms");
    let took = waits(key("escape"), &[]);
    assert!(WHOLE.contains(&took), "it never changes: {took} ms");
    // A page that is empty has only begun to load, and one that was asked for with Return may still turn into another one.
    let took = waits(key("escape"), &[(50, empty), (900, new)]);
    assert!((1130..1500).contains(&took), "it is empty first: {took} ms");
    let took = waits(key("return"), &[(50, new), (500, |now| shows(now, OLD))]);
    assert!((1080..1500).contains(&took), "it is another page first: {took} ms");
    // Without a picture nobody can tell.
    let game = game();
    change(|now| now.board = None);
    let began = Instant::now();
    game.act(json!([key("escape"), {"type": "wait", "ms": 300}])).unwrap();
    assert!(began.elapsed() >= Duration::from_millis(300));
}

#[test]
fn an_app_or_a_file_that_is_open_already_is_ready_without_a_change() {
    let app = json!({"type": "open_app", "app": "Games"});
    let took = waits(app.clone(), &[]);
    assert!((240..700).contains(&took), "it is there: {took} ms");
    let took = waits_so(empty, app.clone(), &[]);
    assert!(WHOLE.contains(&took), "it shows nothing: {took} ms");
    let took = waits_so(empty, app.clone(), &[(500, new)]);
    assert!((740..1250).contains(&took), "it shows something after a while: {took} ms");
    // It has no window before.
    let took = waits_so(|now| now.parts[1].pid = 9, app, &[(400, |now| now.parts[1].pid = 2)]);
    assert!((1000..1450).contains(&took), "it is only starting: {took} ms");
    // The document may still open in a window of its own.
    let file = json!({"type": "open", "path": "/tmp", "app": "Games"});
    let took = waits(file.clone(), &[]);
    assert!((1000..1400).contains(&took), "a file: {took} ms");
    let took = waits(file, &[(500, another)]);
    assert!((1100..1499).contains(&took), "a file in a window of its own: {took} ms");
}

/// Another window of the same app opens, with the same in it.
fn another(now: &mut Desktop) {
    let window = now.parts[NUMBER as usize].clone();
    now.parts[NUMBER as usize].pid = 9;
    now.parts.push(window);
}

#[test]
fn a_window_that_opens_during_the_wait_is_the_change() {
    let took = waits(key("escape"), &[(300, another)]);
    assert!((550..1000).contains(&took), "{took} ms");
}

const FILM: [i32; 4] = [200, 200, 360, 360];

fn film(now: &mut Desktop, films: &[[i32; 4]]) {
    new(now);
    now.board.as_mut().unwrap().films = films.to_vec();
}

#[test]
fn what_goes_on_moving_in_one_part_holds_nobody_up_and_a_page_that_builds_itself_does() {
    for step in ["escape", "return"] {
        let took = waits(key(step), &[(100, |now| film(now, &[FILM]))]);
        assert!((1000..1400).contains(&took), "a film after {step}: {took} ms");
        let took = waits(key(step), &[(100, |now| film(now, &[FILM, [80, 200, 120, 240]]))]);
        assert!((1000..1400).contains(&took), "a film and an advertisement after {step}: {took} ms");
        let took = waits(key(step), &[(100, |now| film(now, &[[80, 60, 480, 420]]))]);
        assert!(WHOLE.contains(&took), "nearly all of the window after {step}: {took} ms");
        // Only the film moves, so what the step does is still to come.
        let took = waits_so(|now| film(now, &[FILM]), key(step), &[]);
        assert!(WHOLE.contains(&took), "it played before {step}: {took} ms");
        let took = waits(key(step), &[(100, |now| (empty(now), now.board.as_mut().unwrap().films = vec![FILM]).0)]);
        assert!(WHOLE.contains(&took), "a spinner on an empty page after {step}: {took} ms");
    }
    // Line after line it is filled, with a film in it from the beginning, and without one.
    let lines: Vec<Turn> = vec![
        (100, |now| film(now, &[FILM])),
        (250, |now| shows(now, &OLD[..10])),
        (400, |now| shows(now, &OLD[..18])),
        (550, |now| shows(now, &OLD[..26])),
        (700, |now| shows(now, &OLD[..34])),
        (850, |now| shows(now, &OLD[..42])),
        (1000, |now| shows(now, &OLD[..50])),
        (1150, |now| shows(now, &OLD[..58])),
        (1300, |now| shows(now, &NEW[..58])),
        (1450, |now| shows(now, OLD)),
    ];
    let took = waits(key("return"), &lines);
    assert!(WHOLE.contains(&took), "with a film: {took} ms");
    let lines = [&[(100, new as fn(&mut Desktop))], &lines[1..]].concat();
    let took = waits(key("return"), &lines);
    assert!(WHOLE.contains(&took), "without one: {took} ms");
}

#[test]
fn the_text_that_was_typed_is_not_the_change_and_neither_is_a_list_that_was_only_emptied() {
    let took = waits(entry(EMPTY[0], "7"), &[]);
    assert!(WHOLE.contains(&took), "at a place: {took} ms");
    let choose = |now: &mut Desktop| now.board.as_mut().unwrap().chosen = EMPTY[0];
    let took = waits_so(choose, key("7"), &[]);
    assert!(WHOLE.contains(&took), "wherever the keyboard is: {took} ms");
    let took = waits(entry(EMPTY[0], "7"), &[(300, new)]);
    assert!((850..1400).contains(&took), "something was found: {took} ms");
    let took = waits_so(choose, key("7"), &[(300, new)]);
    assert!((850..1400).contains(&took), "wherever the keyboard is, something was found: {took} ms");
    let took = waits(entry(EMPTY[0], "7"), &[(50, |now| shows(now, "........48")), (750, new)]);
    assert!((1300..1499).contains(&took), "the list is empty for a while: {took} ms");
}

/// The AI got a picture in which the page was still loading, and had to look once more, which took it five seconds.
#[test]
fn the_page_that_a_link_opens_is_there_when_the_steps_are_over() {
    let takes = |role: &'static str, step: Value, care: Care| {
        let game = game();
        change(move |now| {
            let mut link = now.parts[3].clone();
            (link.facts.role, link.facts.label, link.facts.frame.x) = (role.into(), "Easy".into(), 160.0);
            now.parts.push(link);
        });
        game.look();
        change(|now| {
            now.next = Some(Box::new(|_| {
                thread::spawn(|| {
                    change(empty);
                    sleep(Duration::from_millis(700));
                    change(new);
                });
            }));
        });
        let began = Instant::now();
        assert_eq!(game.act_so(json!([step]), care).map_err(|e| e.message).unwrap().len(), 1);
        began.elapsed().as_millis()
    };
    let (easy, loads) =
        (json!({"type": "click", "name": "Easy", "app": "Games"}), Care { loads: true, ..Care::default() });
    let took = takes("AXLink", easy.clone(), loads.clone());
    assert!((1290..1900).contains(&took), "it is there, and rests: {took} ms");
    let took = takes("AXButton", easy.clone(), loads.clone());
    assert!(took < 600, "a button opens no page: {took} ms");
    let took = takes("AXLink", easy, Care::default());
    assert!(took < 600, "nobody looks at it: {took} ms");
    let place = json!({"type": "click", "x": 85, "y": 9, "window": NUMBER, "app": "Games"});
    let took = takes("AXLink", place, loads);
    assert!((1290..1900).contains(&took), "it is given by its place: {took} ms");
}

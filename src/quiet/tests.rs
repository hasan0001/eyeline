//! What an owner and an AI notice of the actions in the background, on the fake desktop.

use super::desk::Part;
use super::menu::Shortcut;
use super::*;
use crate::hand::News;
use crate::hub::{Hub, lock};
use crate::input::driver::{DESKTOP, Desktop, desktop as windows};
use crate::input::tests::{act, published_frame};
use crate::input::{Input, Outcome};
use crate::settings::Store;
use serde_json::{Value as Json, json};
use std::sync::MutexGuard;
use std::thread;

/// The owner works in the browser, which covers the whole screen. Mail lies behind it.
struct Desk {
    hub: Arc<Hub>,
    input: Input,
    owner: Arc<Store>,
    home: std::path::PathBuf,
    _turn: MutexGuard<'static, ()>,
}

const BROWSER: u32 = 1;
const MAIL: u32 = 2;

impl Drop for Desk {
    fn drop(&mut self) {
        // Else a browser of this test is let go in the middle of the next one.
        self.input.end();
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

fn change<T>(f: impl FnOnce(&mut Desktop) -> T) -> T {
    f(&mut lock(&DESKTOP))
}

/// Something at a place of the desktop. All lie in the first window unless a test says otherwise.
fn part(role: &str, label: &str, (x, y, w, h): (i32, i32, i32, i32)) -> Part {
    let frame = Rect { x: x.into(), y: y.into(), w: w.into(), h: h.into() };
    let facts = Facts { role: role.into(), label: label.into(), enabled: true, frame, ..Facts::default() };
    Part { pid: MAIL, inside: 1, facts, ..Part::default() }
}

fn button(label: &str, y: i32) -> Part {
    Part { can: &["AXPress"], ..part("AXButton", label, (200, y, 100, 30)) }
}

fn field(label: &str, y: i32) -> Part {
    let field = part("AXTextField", label, (200, y, 300, 30));
    Part { sets: &["AXFocused", "AXSelectedText", "AXValue"], ..field }
}

/// The parts of Mail's window. The first of them has the number 2.
fn desk(parts: Vec<Part>) -> Desk {
    let _turn = windows(&[("Browser", 0..2020), ("Mail", 0..2020)]);
    let window = Part { inside: 0, ..part("AXWindow", "Inbox", (100, 50, 900, 900)) };
    change(|now| {
        now.parts = [Part::default(), window].into_iter().chain(parts).collect();
        now.cursor = (333, 444);
    });
    let hub = Hub::new();
    published_frame(&hub, 1);
    let home = std::env::temp_dir().join(format!("eyeline-quiet-{}", std::process::id()));
    let owner = Store::open(home.join("settings.json")).unwrap();
    Desk { input: Input::start(true, owner.clone()).ok().unwrap(), hub, owner, home, _turn }
}

impl Desk {
    fn act(&self, body: Json) -> Result<Vec<Outcome>, String> {
        act(&self.input, &self.hub, body).map_err(|e| e.message)
    }

    /// The one action went this way, and the apps received this. The owner's pointer and app are where they were.
    fn does(&self, body: Json, result: How, got: &[&str]) {
        let did = self.act(body.clone());
        assert_eq!(did, Ok(vec![Outcome::of(By::Background, result)]), "{body}");
        assert_eq!(change(|now| std::mem::take(&mut now.got)), got, "{body}");
        self.owner_is_undisturbed();
    }

    fn owner_is_undisturbed(&self) {
        change(|now| assert_eq!((now.cursor, now.keyboard), ((333, 444), Some(BROWSER))));
    }

    /// Nothing at all happened, for this reason.
    fn refuses(&self, body: Json, because: &str) {
        let error = self.act(body.clone()).unwrap_err();
        assert!(error.contains(because), "{body}: {error}");
        assert_eq!(change(|now| std::mem::take(&mut now.got)), [""; 0], "{body}");
        self.owner_is_undisturbed();
    }

    /// The action cannot be done in the background, and is left to the real mouse or keyboard.
    fn needs_the_mouse(&self, mut body: Json, because: &str) {
        body["mode"] = "background".into();
        self.refuses(body.clone(), because);
        body.as_object_mut().unwrap().remove("mode");
        let did = self.act(body.clone()).unwrap();
        assert_eq!(did, [Outcome::of(By::Mouse, How::Sent)], "{body}");
        change(|now| now.got.clear());
        self.owner_is_undisturbed();
    }
}

/// A click at a point of the desktop, in the pixels of the picture.
fn at(x: i32, y: i32) -> Json {
    json!({"type": "click", "x": f64::from(x - 100) / 1.5, "y": f64::from(y - 50) / 1.5, "app": "Mail"})
}

#[test]
fn a_covered_button_is_pressed_while_the_owner_works_on_in_another_app() {
    let desk = desk(vec![button("Send", 100), Part { inside: 2, ..part("AXStaticText", "Send", (220, 105, 40, 20)) }]);
    change(|now| now.owner_busy = true);
    // The words on a button belong to it.
    for place in [(205, 101), (230, 110)] {
        desk.does(at(place.0, place.1), How::Sent, &["Mail got AXPress \"Send\""]);
    }
    assert_eq!((desk.input.state(), desk.input.human_epoch()), ("agent", 0), "nobody had to wait");
}

#[test]
fn a_control_that_shows_its_state_proves_that_it_was_clicked() {
    let tick = Part { can: &["AXPress"], ..part("AXCheckBox", "Unread", (200, 100, 20, 20)) };
    let row = Part { sets: &["AXSelected"], ..part("AXRow", "", (200, 200, 300, 20)) };
    let name = Part { inside: 3, sets: &["AXFocused"], ..part("AXTextField", "Letter 1", (210, 200, 200, 20)) };
    let desk = desk(vec![tick, row, name]);
    desk.does(at(205, 105), How::Done, &["Mail got AXPress \"Unread\""]);
    // The name in a row is a field, but a click there means the row.
    desk.does(at(220, 210), How::Done, &["Mail got AXSelected=true in \"\""]);
}

#[test]
fn an_action_that_may_have_happened_is_never_done_a_second_time() {
    let desk = desk(vec![Part { answers: Some(Fault::Perhaps), ..button("Buy", 100) }]);
    desk.does(at(205, 105), How::Sent, &["Mail got AXPress \"Buy\""]);
}

#[test]
fn what_the_app_does_not_take_in_the_background_is_left_to_the_mouse_or_refused() {
    let picture = part("AXImage", "Photo", (200, 100, 100, 100));
    let desk =
        desk(vec![picture, Part { facts: Facts { enabled: false, ..button("Undo", 300).facts }, ..button("", 300) }]);
    desk.needs_the_mouse(at(250, 150), "Mail has no control there that works in the background");
    desk.needs_the_mouse(json!({"type": "drag", "from": [80, 40], "to": [300, 40], "app": "Mail"}), "only sliders");
    let held = json!({"type": "click", "x": 80, "y": 40, "app": "Mail", "modifiers": ["cmd"]});
    desk.needs_the_mouse(held, "works in the background");
    desk.refuses(at(205, 305), "\"Undo\" is greyed out");
}

#[test]
fn an_app_without_controls_of_its_own_gets_the_real_mouse_and_its_menu_commands_in_the_background() {
    let bar = Part { inside: 0, ..part("AXMenuBar", "", (0, 0, 900, 20)) };
    let item = |inside, label: &str| Part { inside, ..part("AXMenuItem", label, (0, 0, 0, 0)) };
    let new = Shortcut::new("n", &[Modifier::Meta]);
    let render = Shortcut::new("m", &[Modifier::Ctrl, Modifier::Meta]);
    let desk = desk(vec![
        bar,
        item(2, "Apple"),
        item(2, "File"),
        Part { shortcut: Some(new), ..item(4, "New") },
        Part { shortcut: Some(render), facts: Facts { enabled: false, ..item(4, "Render").facts }, ..item(4, "") },
    ]);
    change(|now| now.parts[1].kind = Some(Kind::Canvas));
    let key = |key: &str, held: Json| json!({"type": "key", "key": key, "modifiers": held, "app": "Mail"});
    desk.does(key("N", json!(["cmd"])), How::Sent, &["Mail got AXPress \"New\""]);
    desk.needs_the_mouse(key("m", json!(["ctrl", "cmd"])), "greyed out while Mail is in the background");
    desk.needs_the_mouse(key("b", json!([])), "no menu of Mail has that key");
    desk.needs_the_mouse(at(250, 150), "works in the background");
}

#[test]
fn a_command_key_that_no_menu_has_never_goes_to_a_native_app_unseen() {
    let desk = desk(vec![Part { facts: Facts { focused: true, ..field("To", 100).facts }, ..field("", 100) }]);
    let key = |key: &str, held: Json| json!({"type": "key", "key": key, "modifiers": held, "app": "Mail"});
    // Such a key only works by way of the menus, which it does not reach from here.
    desk.needs_the_mouse(key("k", json!(["cmd"])), "no menu of Mail has that key");
    desk.does(key("left", json!(["alt"])), How::Sent, &["Mail got posted Alt+left"]);
}

#[test]
fn select_all_copy_and_cut_work_without_the_menus_that_a_covered_app_greys_out() {
    let bar = Part { inside: 0, ..part("AXMenuBar", "", (0, 0, 900, 20)) };
    let item = |inside, label: &str| Part { inside, ..part("AXMenuItem", label, (0, 0, 0, 0)) };
    let mut parts = vec![bar, item(2, "Apple"), item(2, "Edit")];
    parts.extend(["a", "c", "x", "z"].map(|key| {
        let mut greyed = item(4, key);
        (greyed.facts.enabled, greyed.shortcut) = (false, Some(Shortcut::new(key, &[Modifier::Meta])));
        greyed
    }));
    let facts = Facts { focused: true, value: Some("old".into()), ..field("To", 100).facts };
    parts.push(Part { facts, sets: &["AXFocused", "AXSelectedText", "AXSelectedTextRange"], ..field("", 100) });
    let desk = desk(parts);
    let key = |key: &str| json!({"type": "key", "key": key, "modifiers": ["cmd"], "app": "Mail"});
    desk.does(key("a"), How::Done, &["Mail got AXSelectedTextRange=0+3 in \"To\""]);
    desk.does(key("c"), How::Done, &["copied \"old\""]);
    desk.does(key("x"), How::Done, &["copied \"old\"", "Mail got AXSelectedText=\"\" in \"To\""]);
    desk.needs_the_mouse(key("z"), "greyed out while Mail is in the background");
}

#[test]
fn the_media_key_goes_to_whatever_plays_and_needs_no_app_and_no_still_hands() {
    let desk = desk(vec![]);
    change(|now| now.owner_busy = true);
    desk.does(
        json!({"type": "key", "key": "playpause", "mode": "background"}),
        How::Sent,
        &["nobody got the media key"],
    );
}

#[test]
fn text_goes_into_the_field_that_was_clicked_and_lines_end_with_a_key() {
    let desk = desk(vec![field("To", 100), field("Subject", 200)]);
    let did = desk.act(json!([at(210, 110), {"type": "type", "text": "Caf\u{e9} \u{1F600}"}])).unwrap();
    assert_eq!(did, vec![Outcome::of(By::Background, How::Done); 2]);
    change(|now| assert_eq!(now.got[1], "Mail got AXSelectedText=\"Caf\u{e9} \u{1F600}\" in \"To\""));
    change(|now| {
        now.got.clear();
        // The tab leads to the next field.
        now.next = Some(Box::new(|now| {
            now.next = Some(Box::new(|now| {
                (now.parts[2].facts.focused, now.parts[3].facts.focused) = (false, true);
            }));
        }));
    });
    desk.does(
        json!({"type": "type", "text": "a\tb"}),
        How::Sent,
        &[
            "Mail got AXSelectedText=\"a\" in \"To\"",
            "Mail got posted tab",
            "Mail got AXSelectedText=\"b\" in \"Subject\"",
        ],
    );
}

#[test]
fn nothing_is_typed_into_a_password_field_and_its_content_is_never_told() {
    let secret =
        Facts { subrole: "AXSecureTextField".into(), value: Some("hunter2".into()), ..field("Password", 100).facts };
    let desk = desk(vec![Part { facts: secret, ..field("", 100) }, field("Name", 200)]);
    let shown = desk.input.elements.of(Some("Mail"), false).unwrap().elements;
    assert_eq!((shown[0].label.as_str(), &shown[0].value), ("Password", &None));
    desk.refuses(json!({"type": "type", "text": "x", "element": shown[0].id}), "a password field");
    // One that comes up in the middle of a text ends it.
    change(|now| {
        now.parts[3].facts.focused = true;
        now.next = Some(Box::new(|now| {
            (now.parts[2].facts.focused, now.parts[3].facts.focused) = (true, false);
        }));
    });
    let error = desk.act(json!({"type": "type", "text": "me\tsecret", "app": "Mail"})).unwrap_err();
    assert!(error.contains("password field") && error.contains("the first 2 characters"), "{error}");
}

#[test]
fn beside_the_owner_in_another_window_of_the_same_app_only_its_controls_are_used() {
    let mut second = part("AXWindow", "Letter", (1100, 50, 700, 900));
    second.inside = 0;
    let send = Part {
        inside: 2,
        facts: Facts { frame: Rect { x: 1200.0, ..button("", 100).facts.frame }, ..button("Send", 100).facts },
        ..button("", 100)
    };
    let desk = desk(vec![second, send]);
    // The owner is in the first window, and does not stop.
    change(|now| (now.keyboard, now.owner_busy) = (Some(MAIL), true));
    let did = desk.act(at(1210, 110)).unwrap();
    assert_eq!(did[0].by, By::Background);
    let quietly = |mut body: Json| {
        body["mode"] = "background".into();
        desk.act(body).unwrap_err()
    };
    let error = quietly(at(1300, 500));
    assert!(error.contains("the owner is using another window of Mail"), "{error}");
}

#[test]
fn in_the_window_where_the_owner_works_the_action_waits_for_them() {
    let desk = desk(vec![button("Send", 100)]);
    change(|now| (now.keyboard, now.owner_busy) = (Some(MAIL), true));
    let error = desk.act(at(205, 105)).unwrap_err();
    assert!(error.contains("the whole time"), "{error}");
    change(|now| assert!(now.got.is_empty()));
    change(|now| now.owner_busy = false);
    assert_eq!(desk.act(at(205, 105)).unwrap()[0].by, By::Background);
}

#[test]
fn a_page_in_a_new_browser_takes_a_click_that_is_sent_to_it_and_an_older_one_needs_the_mouse() {
    let kind = |takes_clicks| Some(Kind::Chromium { takes_clicks, electron: false });
    let picture = part("AXImage", "Map", (200, 100, 100, 100));
    let desk = desk(vec![picture, button("Buy", 300)]);
    change(|now| now.parts[1].kind = kind(true));
    desk.does(at(250, 200), How::Sent, &["Mail got posted Left click 1 at 250 200"]);
    let twice = json!({"type": "click", "x": 100, "y": 100, "count": 2, "app": "Mail"});
    desk.does(
        twice,
        How::Sent,
        &["Mail got posted Left click 1 at 250 200", "Mail got posted Left click 2 at 250 200"],
    );
    desk.does(at(205, 305), How::Sent, &["Mail got AXPress \"Buy\""]);
    // A right click sent this way can arrive as a left one.
    let right = json!({"type": "click", "x": 100, "y": 100, "button": "right", "app": "Mail"});
    desk.needs_the_mouse(right, "works in the background");
    change(|now| now.parts[1].kind = kind(false));
    desk.needs_the_mouse(at(250, 200), "works in the background");
}

/// A page in a new browser, with one picture that fills it and tells nothing of what it shows.
fn board() -> Desk {
    let desk = desk(vec![part("AXImage", "", (100, 100, 800, 800))]);
    change(|now| {
        now.parts[1].kind = Some(NEW_BROWSER);
        now.parts[1].facts.focused = true;
    });
    desk
}

const NEW_BROWSER: Kind = Kind::Chromium { takes_clicks: true, electron: false };
const OLD_BROWSER: Kind = Kind::Chromium { takes_clicks: false, electron: false };

#[test]
fn the_words_in_a_window_are_told_line_by_line() {
    let words = |text: &str, place| {
        let mut part = part("AXStaticText", "", place);
        part.facts.value = Some(text.into());
        part
    };
    let desk = desk(vec![
        words("45 euros", (400, 202, 90, 20)),
        button("Approve", 260),
        words("Order 1", (200, 200, 90, 20)),
        words(" ", (200, 230, 90, 20)),
        words("Open orders", (200, 120, 90, 20)),
        words("Far below", (200, 4000, 90, 20)),
    ]);
    assert_eq!(desk.input.elements.texts(Some("Mail")).unwrap(), ["Open orders", "Order 1 | 45 euros"]);
}

#[test]
fn what_a_page_draws_itself_is_clicked_at_the_very_place() {
    let press = |role, label, place| Part { can: &["AXPress", "AXShowMenu"], ..part(role, label, place) };
    let desk = desk(vec![
        press("AXImage", "Map", (200, 100, 400, 200)),
        press("AXGroup", "Timeline", (200, 300, 600, 40)),
        Part { inside: 3, ..part("AXStaticText", "00:05", (240, 310, 30, 20)) },
        press("AXButton", "Board", (200, 400, 300, 300)),
        press("AXGroup", "", (600, 400, 40, 40)),
        press("AXLink", "Story", (700, 400, 200, 200)),
        press("AXButton", "Buy", (200, 720, 300, 40)),
    ]);
    change(|now| now.parts[1].kind = Some(NEW_BROWSER));
    // Pressed as a whole, none of these would hear where.
    for (x, y) in [(250, 200), (250, 320), (250, 500), (625, 425)] {
        desk.does(at(x, y), How::Sent, &[&format!("Mail got posted Left click 1 at {x} {y}")]);
    }
    desk.does(at(750, 450), How::Sent, &["Mail got AXPress \"Story\""]);
    desk.does(at(250, 740), How::Sent, &["Mail got AXPress \"Buy\""]);
    // Chosen from the list, it is meant as a whole.
    let shown = desk.input.elements.of(Some("Mail"), false).unwrap().elements;
    let board = shown.iter().find(|one| one.label == "Board").unwrap().id;
    desk.does(json!({"type": "click", "element": board}), How::Sent, &["Mail got AXPress \"Board\""]);

    let right = |x, y| {
        let mut action = at(x, y);
        action["button"] = "right".into();
        action
    };
    desk.needs_the_mouse(right(250, 200), "exact place");
    desk.does(right(250, 740), How::Sent, &["Mail got AXShowMenu \"Buy\""]);
}

#[test]
fn a_press_is_never_passed_off_as_a_click_at_a_place() {
    let press = |role, label, place| Part { can: &["AXPress"], ..part(role, label, place) };
    let desk = desk(vec![
        press("AXGroup", "Map", (200, 100, 400, 200)),
        press("AXImage", "Icon", (200, 400, 24, 24)),
        press("AXSlider", "Volume", (300, 400, 60, 20)),
        press("AXButton", "Tile", (200, 500, 300, 300)),
    ]);
    for (kind, like_windows) in
        [(Kind::Safari, false), (OLD_BROWSER, false), (Kind::Native, false), (Kind::Native, true)]
    {
        change(|now| (now.parts[1].kind, now.like_windows) = (Some(kind), like_windows));
        desk.needs_the_mouse(at(250, 200), "exact place");
        desk.needs_the_mouse(at(310, 410), "exact place");
        desk.does(at(205, 405), How::Sent, &["Mail got AXPress \"Icon\""]);
        // An app that says button means one. In a page anything can.
        match kind {
            Kind::Native => desk.does(at(250, 600), How::Sent, &["Mail got AXPress \"Tile\""]),
            _ => desk.needs_the_mouse(at(250, 600), "exact place"),
        }
    }
    desk.owner_is_undisturbed();
}

#[test]
fn a_click_into_a_text_puts_the_cursor_there_where_the_app_takes_one() {
    let area = |text: &str| {
        let facts = Facts { value: Some(text.into()), ..part("AXTextArea", "Letter", (200, 100, 400, 300)).facts };
        Part { facts, sets: &["AXFocused"], ..part("", "", (0, 0, 0, 0)) }
    };
    let desk = desk(vec![area("Dear Ann")]);
    change(|now| now.parts[1].kind = Some(NEW_BROWSER));
    desk.does(at(250, 200), How::Sent, &["Mail got posted Left click 1 at 250 200"]);
    change(|now| now.parts[2].facts.value = Some("\n".into()));
    desk.does(at(250, 200), How::Done, &["Mail got AXFocused=true in \"Letter\""]);
    // Elsewhere it has the keyboard, but nobody knows where its cursor is.
    change(|now| (now.parts[1].kind, now.parts[2].facts.value) = (None, Some("Dear Ann".into())));
    desk.does(at(250, 200), How::Sent, &[]);
}

/// Text for a point of the desktop.
fn type_at(x: i32, y: i32, text: &str) -> Json {
    let mut action = at(x, y);
    (action["type"], action["text"]) = ("type".into(), text.into());
    action
}

#[test]
fn text_with_a_place_goes_where_it_is_clicked_and_counts_as_one_action() {
    let desk = board();
    let place = type_at(250, 200, "ab");
    desk.does(
        place.clone(),
        How::Sent,
        &["Mail got posted Left click 1 at 250 200", "Mail got posted a", "Mail got posted b"],
    );
    // It names no app, so the one at that place is meant.
    let mut mouse = place;
    mouse["mode"] = "mouse".into();
    assert_eq!(desk.act(mouse).unwrap(), [Outcome::of(By::Mouse, How::Sent)]);
    change(|now| assert_eq!(now.got, ["Mail got Left press 1", "Mail got Left release 1", "Mail got \"ab\""]));
}

#[test]
fn a_stop_ends_a_long_request_between_any_two_steps() {
    let desk = board();
    let steps: Vec<Json> = (0..100).map(|i| type_at(120 + i, 200, "5")).collect();
    for after in [1, 2, 31] {
        std::thread::scope(|scope| {
            let long = scope.spawn(|| act(&desk.input, &desk.hub, Json::Array(steps.clone())).unwrap_err());
            while change(|now| now.got.len()) < after && !long.is_finished() {
                std::thread::yield_now();
            }
            let since = Instant::now();
            desk.input.halt(None);
            let refused = long.join().unwrap();
            println!("it ended {:?} after the stop", since.elapsed());
            assert_eq!(refused.message, crate::input::STOPPED);
            assert!(since.elapsed() < Duration::from_millis(150));
            assert!(change(|now| now.got.len()) <= after + 2 && refused.did.len() <= after / 2 + 1);
        });
        desk.input.lift(None);
        change(|now| now.got.clear());
    }
}

#[test]
fn a_browser_tells_its_page_only_while_somebody_asks_for_it() {
    let desk = desk(vec![field("Search", 100), Part { inside: 2, ..part("AXGroup", "", (200, 100, 9, 9)) }]);
    let trees = || change(|now| std::mem::take(&mut now.trees));
    desk.input.elements.of(Some("Mail"), false).unwrap();
    assert_eq!(trees(), [""; 0], "a native app has nothing to switch on");

    change(|now| now.parts[1].kind = Some(Kind::Chromium { takes_clicks: true, electron: false }));
    desk.act(at(150, 800)).unwrap();
    assert_eq!(trees(), ["Mail tells"], "a click waits for no page");
    desk.act(json!({"type": "type", "text": "x", "app": "Mail", "mode": "background"})).unwrap_err();
    assert_eq!(trees(), ["not yet"; 4], "typing does, once");
    desk.input.elements.of(Some("Mail"), false).unwrap();
    assert_eq!(trees(), [""; 0]);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(trees(), ["Mail stops"]);

    desk.input.elements.wake(Some("Mail")).unwrap();
    desk.input.elements.wake(Some("Mail")).unwrap();
    assert_eq!(trees(), ["Mail tells"], "it is asked early, once, and nobody waits");
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(trees(), ["Mail stops"]);

    desk.input.elements.of(Some("Mail"), true).unwrap();
    assert_eq!(trees().first().map(String::as_str), Some("Mail tells"), "no tab was found without");
    desk.input.end();
    assert_eq!(trees(), ["Mail stops"]);
}

#[test]
fn a_plain_field_of_a_page_is_filled_and_an_editor_gets_real_keys() {
    let inner = Part { inside: 3, ..part("AXGroup", "", (200, 200, 300, 20)) };
    let desk = desk(vec![field("Search", 100), field("Body", 200), inner]);
    change(|now| {
        now.parts[1].kind = Some(Kind::Chromium { takes_clicks: true, electron: false });
        now.parts[2].facts.focused = true;
        now.parts[2].facts.value = Some("cats ".into());
    });
    let hi = json!({"type": "type", "text": "hi", "app": "Mail"});
    desk.does(hi.clone(), How::Sent, &["Mail got AXValue=\"cats hi\" in \"Search\""]);
    change(|now| (now.parts[2].facts.focused, now.parts[3].facts.focused) = (false, true));
    desk.does(hi, How::Sent, &["Mail got posted h", "Mail got posted i"]);
    desk.needs_the_mouse(json!({"type": "type", "text": "\u{1F600}", "app": "Mail"}), "no key of this keyboard");
}

#[test]
fn a_pause_or_a_client_that_hangs_up_ends_a_text_between_two_keys() {
    let desk = desk(vec![field("Body", 100), Part { inside: 2, ..part("AXGroup", "", (200, 100, 300, 20)) }]);
    change(|now| {
        now.parts[1].kind = Some(Kind::Chromium { takes_clicks: true, electron: false });
        now.parts[2].facts.focused = true;
    });
    let owner = desk.owner.clone();
    change(|now| now.next = Some(Box::new(move |_| drop(owner.update(|s| s.paused = true).unwrap()))));
    let error = desk.act(json!({"type": "type", "text": "hello", "app": "Mail"})).unwrap_err();
    assert!(error.contains("paused") && error.contains("the first 1 characters"), "{error}");
    change(|now| assert_eq!(now.got, ["Mail got posted h"]));
}

#[test]
fn a_number_from_the_list_clicks_that_control_until_it_is_gone_or_another() {
    let desk = desk(vec![button("Archive", 100), button("Delete", 200)]);
    let ids = || {
        let list = desk.input.elements.of(Some("Mail"), false).unwrap().elements;
        list.iter().map(|e| (e.id, e.label.clone())).collect::<Vec<_>>()
    };
    let first = ids();
    assert_eq!(first, ids(), "the same control keeps its number");
    let click = |id: u64| json!({"type": "click", "element": id});
    desk.does(click(first[1].0), How::Sent, &["Mail got AXPress \"Delete\""]);
    desk.refuses(json!({"type": "click", "element": first[1].0, "app": "Browser"}), "is in Mail, not in Browser");
    desk.does(json!({"type": "click", "name": "archive", "app": "Mail"}), How::Sent, &["Mail got AXPress \"Archive\""]);
    change(|now| now.parts[2].facts.label = "Buy now".into());
    desk.refuses(click(first[0].0), "another one by now");
    change(|now| now.parts[3].gone = true);
    // The AI hears what is there instead, and need not ask for it in a step of its own.
    desk.refuses(
        click(first[1].0),
        "STOPPED: that control is no longer there, so nothing was done; look again. Mail shows button \"Buy now\".",
    );
    let gone = desk.input.elements.find(first[1].0).err().unwrap();
    assert!(gone.look, "and gets the picture");
    desk.refuses(click(99), "not known");
}

#[test]
fn a_name_that_several_controls_have_is_never_guessed() {
    let desk =
        desk(vec![button("Reply", 100), button("Reply all", 200), button("Copy link", 300), button("Copy text", 400)]);
    desk.does(json!({"type": "click", "name": "reply", "app": "Mail"}), How::Sent, &["Mail got AXPress \"Reply\""]);
    desk.refuses(json!({"type": "click", "name": "copy", "app": "Mail"}), "2 controls match");
    desk.refuses(json!({"type": "click", "name": "print", "app": "Mail"}), "shows no control called");
}

#[test]
fn the_kind_that_an_ai_gives_may_be_said_in_other_words_or_be_wrong_if_the_name_is_right() {
    let desk = desk(vec![button("Chat", 100), button("Send", 200), button("Send later", 300), field("Message", 400)]);
    let click = |name: &str, role: &str| json!({"type": "click", "name": name, "role": role, "app": "Mail"});
    for (name, role) in [("Chat", "button"), ("chat", "tab"), ("Chat", "row"), ("Chat", "sidebar item")] {
        desk.does(click(name, role), How::Sent, &["Mail got AXPress \"Chat\""]);
    }
    let found = |name: &str, role: &str, wants| {
        let target = super::target(&running("Mail").unwrap(), None).unwrap();
        desk.input.elements.named(&target, name, Some(role), wants).map(|spot| spot.called.unwrap().label)
    };
    assert_eq!(found("message", "text field", Wants::Text).unwrap(), "Message");
    assert_eq!(found("Mess", "textbox", Wants::Any).unwrap(), "Message");
    // A part of a name is not enough, and no text goes into a button.
    desk.refuses(click("Sen", "tab"), "shows no control called");
    assert!(found("Send", "field", Wants::Text).is_err());
}

#[test]
fn what_a_step_names_may_still_appear_after_the_step_before_it() {
    let desk = desk(vec![button("New", 100)]);
    let appears = |after: u64| {
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(after));
            change(|now| now.parts.push(button("Save", 200)));
        })
    };
    let click = |name: &str| json!({"type": "click", "name": name, "app": "Mail"});
    let late = appears(300);
    assert_eq!(desk.act(json!([click("New"), click("Save")])).unwrap().len(), 2);
    late.join().unwrap();
    change(|now| now.parts.truncate(3));
    let began = Instant::now();
    let why = desk.act(click("Save")).unwrap_err();
    assert!(began.elapsed() < Duration::from_millis(400), "nothing before it could have opened it");
    assert!(why.contains("STOPPED: Mail shows no control called \"Save\". It shows button \"New\"."), "{why}");
    let why = desk.act(json!([click("New"), click("Save")])).unwrap_err();
    assert!(why.contains("shows no control called"), "{why}");
}

/// So long after now this happens on the desktop. Gives the moment at which it did.
fn later(after: u64, f: impl FnOnce(&mut Desktop) + Send + 'static) -> thread::JoinHandle<Instant> {
    thread::spawn(move || {
        sleep(Duration::from_millis(after));
        change(|now| {
            f(now);
            Instant::now()
        })
    })
}

/// A click on what is called so, which may take so many seconds to come.
fn awaited(name: &str, within: f64) -> Json {
    json!({"type": "click", "name": name, "within": within, "app": "Mail"})
}

/// Gives the moment at which an app gets the next press.
fn arrives() -> std::sync::mpsc::Receiver<Instant> {
    let (tell, hear) = std::sync::mpsc::channel();
    change(|now| now.next = Some(Box::new(move |_| tell.send(Instant::now()).unwrap())));
    hear
}

#[test]
fn what_is_named_with_a_time_is_pressed_as_soon_as_it_is_there_also_as_the_first_step() {
    let desk = desk(vec![button("Play", 100)]);
    let mut took: Vec<Duration> = (0..12)
        .map(|round| {
            let comes = later(300 + round * 17, |now| now.parts.push(button("Skip", 200)));
            let pressed = arrives();
            desk.does(awaited("Skip", 2.0), How::Sent, &["Mail got AXPress \"Skip\""]);
            change(|now| now.parts.truncate(3));
            pressed.recv().unwrap() - comes.join().unwrap()
        })
        .collect();
    took.sort();
    println!("pressed after it came: {:?} in the middle, {:?} at most", took[took.len() / 2], took[took.len() - 1]);
    assert!(took[took.len() / 2] < Duration::from_millis(80), "{took:?}");
    // One that is there already is not waited for.
    change(|now| now.parts.push(button("Skip", 200)));
    let began = Instant::now();
    desk.does(awaited("skip", 2.0), How::Sent, &["Mail got AXPress \"Skip\""]);
    assert!(began.elapsed() < Duration::from_millis(100));
}

#[test]
fn what_is_waited_for_has_the_whole_name_however_it_is_written() {
    let desk = desk(vec![button("Skip intro", 100), button("-10", 150)]);
    for (name, label) in [
        ("Skip", "SKIP \u{bb}"),
        ("don't save", "Don\u{2019}t Save\u{2026}"),
        ("+10", "+10"),
        ("Skip ad", "\u{201c}Skip-ad\u{201d}:"),
        ("Street", "Street *"),
        ("Start \u{25b6}", "Start"),
        ("Volume -", "volume \u{2212}"),
    ] {
        let comes = later(200, move |now| now.parts.push(button(label, 200)));
        desk.does(awaited(name, 2.0), How::Sent, &[&format!("Mail got AXPress {label:?}")]);
        comes.join().unwrap();
        change(|now| now.parts.truncate(4));
    }
    // A part of a name is told with its number, and not pressed.
    let began = Instant::now();
    let stop = act(&desk.input, &desk.hub, awaited("Skip", 0.4)).unwrap_err();
    assert!((400..800).contains(&began.elapsed().as_millis()), "{:?}", began.elapsed());
    let id = desk.input.elements.of(Some("Mail"), false).unwrap().elements[0].id;
    let says = format!(
        "STOPPED: Mail shows no control called \"Skip\", but {id} button \"Skip intro\". It stayed so for 0.4 s."
    );
    assert_eq!((stop.message, stop.look), (says, true));
    // What else is there is told as for any name that is missing.
    let stop = act(&desk.input, &desk.hub, awaited("Next", 0.2)).unwrap_err();
    let says = "STOPPED: Mail shows no control called \"Next\". It shows button \"Skip intro\", button \"-10\". It stayed so \
                for 0.2 s.";
    assert_eq!((stop.message.as_str(), stop.look), (says, true));
    // Without a time all is as it was.
    desk.does(json!({"type": "click", "name": "Skip", "app": "Mail"}), How::Sent, &["Mail got AXPress \"Skip intro\""]);
    // Nobody guesses which of two is meant.
    change(|now| now.parts.extend([button("Next", 200), button("Next", 300)]));
    desk.refuses(awaited("Next", 1.0), "2 controls match");
}

#[test]
fn a_name_with_another_sign_is_another_name() {
    let desk = desk(vec![button("Play", 100)]);
    for (wants, is_there) in [
        ("Volume -", "Volume +"),
        ("Volume", "Volume +"),
        ("-10 s", "+10 s"),
        ("C++", "C"),
        ("A-", "A+"),
        ("Zoom \u{2212}", "Zoom +"),
        ("Pay $5", "Pay \u{20ac}5"),
        ("50 % off", "50 off"),
        // Any other sign may be missing, but not be another one.
        ("Price \u{25b2}", "Price \u{25bc}"),
        ("Page \u{bb}", "Page \u{ab}"),
    ] {
        change(|now| now.parts.push(button(is_there, 200)));
        desk.refuses(awaited(wants, 0.1), "It stayed so for 0.1 s.");
        change(|now| now.parts.truncate(3));
    }
    // The right one is there too, and cannot be used yet.
    let mut less = button("Volume -", 200);
    less.facts.enabled = false;
    change(|now| now.parts.extend([less, button("Volume +", 300)]));
    let turns = later(200, |now| now.parts[3].facts.enabled = true);
    desk.does(awaited("Volume -", 2.0), How::Sent, &["Mail got AXPress \"Volume -\""]);
    turns.join().unwrap();
}

#[test]
fn of_several_with_the_whole_name_none_is_guessed_and_none_with_only_a_part_of_it_is_taken() {
    let link = |label: &str, y| Part { can: &["AXPress"], ..part("AXLink", label, (400, y, 100, 30)) };
    let desk = desk(vec![link("Next", 100), link("Next", 200), button("Next month", 300)]);
    let mut next = awaited("Next", 0.2);
    next["role"] = "button".into();
    desk.refuses(next, "2 controls match \"Next\"");
    // One of the two being greyed out does not say that the other one is meant.
    change(|now| now.parts[3].facts.enabled = false);
    desk.refuses(awaited("Next", 0.2), "2 controls match \"Next\"");
    change(|now| now.parts.truncate(2));
    change(|now| now.parts.extend([button("Skip: ad", 100), button("Skip-ad", 200), button("Skip ad in 5", 300)]));
    desk.refuses(awaited("Skip ad", 0.2), "2 controls match \"Skip ad\"");
    // The one that is written just so is meant.
    desk.does(awaited("skip-ad", 0.2), How::Sent, &["Mail got AXPress \"Skip-ad\""]);
}

#[test]
fn what_the_ai_says_of_the_kind_counts_and_it_may_only_have_guessed() {
    let link = |label: &str| Part { can: &["AXPress"], ..part("AXLink", label, (400, 100, 100, 30)) };
    let button_named = |label: &str, is_on: bool| {
        let mut button = button(label, 200);
        button.facts.enabled = is_on;
        button
    };
    let download = |within: f64| {
        let mut step = awaited("Download", within);
        step["role"] = "button".into();
        step
    };
    let desk = desk(vec![link("Download"), button_named("Download \u{bb}", false)]);
    // The button is greyed out, and the link beside it is not meant.
    let stop = act(&desk.input, &desk.hub, download(0.2)).unwrap_err();
    assert!(stop.look && stop.message.contains(" button \"Download \u{bb}\" greyed out."), "{}", stop.message);
    let turns = later(300, |now| now.parts[3].facts.enabled = true);
    desk.does(download(2.0), How::Sent, &["Mail got AXPress \"Download \u{bb}\""]);
    turns.join().unwrap();
    // The button still has to come.
    change(|now| now.parts.truncate(3));
    let comes = later(300, move |now| now.parts.push(button_named("Download \u{bb}", true)));
    desk.does(download(2.0), How::Sent, &["Mail got AXPress \"Download \u{bb}\""]);
    comes.join().unwrap();
    // None comes, so the AI has only guessed that it is a button.
    change(|now| now.parts.truncate(3));
    let began = Instant::now();
    desk.does(download(0.4), How::Sent, &["Mail got AXPress \"Download\""]);
    assert!(began.elapsed() >= Duration::from_millis(400), "{:?}", began.elapsed());
    // What comes only now is what was waited for, whatever its kind.
    change(|now| now.parts.truncate(2));
    let comes = later(300, move |now| now.parts.push(link("Download")));
    let pressed = arrives();
    desk.does(download(2.0), How::Sent, &["Mail got AXPress \"Download\""]);
    let took = pressed.recv().unwrap() - comes.join().unwrap();
    assert!(took < Duration::from_millis(300), "{took:?}");
    // A field that also gives choices is a field for whoever wants to type.
    let search = Part { sets: &["AXFocused", "AXSelectedText"], ..part("AXComboBox", "Search", (200, 100, 300, 30)) };
    change(|now| now.parts.push(search));
    let types =
        json!({"type": "type", "name": "Search", "role": "textbox", "text": "tea", "within": 1.5, "app": "Mail"});
    let began = Instant::now();
    desk.act(types).unwrap();
    assert!(began.elapsed() < Duration::from_millis(400), "{:?}", began.elapsed());
}

#[test]
fn an_app_that_is_slow_to_tell_what_it_shows_is_asked_for_half_of_the_time_at_most() {
    let desk = desk(vec![button("Play", 100), button("Pause", 200)]);
    let slow = Duration::from_millis(130);
    change(|now| (now.slow, now.asked) = (slow, 0));
    let began = Instant::now();
    // The last two looks come right after each other, because the answer says what is there.
    let stop = act(&desk.input, &desk.hub, awaited("Skip", 1.9)).unwrap_err();
    let (took, asked) = (began.elapsed(), change(|now| (std::mem::take(&mut now.slow), now.asked).1));
    let share = slow.as_secs_f64() * asked as f64 / took.as_secs_f64();
    println!("asked {asked} times in {took:?}, {share:.2} of the time");
    assert!(share < 0.75, "{share:.2} of the time: {}", stop.message);
}

#[test]
fn what_is_greyed_out_is_waited_for_until_it_can_be_pressed() {
    let mut skip = button("Skip", 200);
    skip.facts.enabled = false;
    let desk = desk(vec![skip]);
    let turns = later(300, |now| now.parts[2].facts.enabled = true);
    desk.does(awaited("Skip", 2.0), How::Sent, &["Mail got AXPress \"Skip\""]);
    turns.join().unwrap();
    change(|now| now.parts[2].facts.enabled = false);
    let stop = act(&desk.input, &desk.hub, awaited("Skip", 0.2)).unwrap_err();
    assert!(
        stop.look && stop.message.ends_with(" button \"Skip\" greyed out. It stayed so for 0.2 s."),
        "{}",
        stop.message
    );
}

#[test]
fn a_text_waits_for_its_field_and_not_for_something_else_of_that_name() {
    let desk = desk(vec![part("AXRow", "Rice", (200, 100, 400, 30))]);
    let comes = later(300, |now| now.parts.push(field("Rice", 200)));
    let types = json!({"type": "type", "name": "Rice", "text": "2", "within": 2, "app": "Mail"});
    desk.does(types, How::Done, &["Mail got AXFocused=true in \"Rice\"", "Mail got AXSelectedText=\"2\" in \"Rice\""]);
    comes.join().unwrap();
    change(|now| now.parts.truncate(3));
    let types = json!({"type": "type", "name": "Rice", "text": "2", "within": 0.2, "app": "Mail"});
    let why = desk.act(types).unwrap_err();
    assert!(
        why.starts_with("STOPPED: Mail shows no field called \"Rice\", but ") && why.contains(" row \"Rice\"."),
        "{why}"
    );
}

#[test]
fn a_stop_a_pause_or_a_client_that_hangs_up_ends_the_wait_for_a_name_at_once() {
    let desk = desk(vec![button("Play", 100)]);
    let hangs_up = Arc::new(std::sync::atomic::AtomicBool::new(false));
    for (how, says) in [("stop", crate::input::STOPPED), ("pause", "paused"), ("gone", "hung up")] {
        std::thread::scope(|scope| {
            let waits = scope.spawn(|| {
                let there = hangs_up.clone();
                let waits = Arc::new(move || !there.load(std::sync::atomic::Ordering::SeqCst));
                let asker = crate::input::Asker {
                    session: String::new(),
                    task: Default::default(),
                    waits,
                    since: 0,
                    care: Default::default(),
                };
                let items = crate::input::parse_items(&awaited("Skip", 2.0)).unwrap();
                (desk.input.act(&desk.hub, items, asker).unwrap_err().message, Instant::now())
            });
            sleep(Duration::from_millis(200));
            let since = Instant::now();
            match how {
                "stop" => desk.input.halt(None),
                "pause" => drop(desk.owner.update(|s| s.paused = true).unwrap()),
                _ => hangs_up.store(true, std::sync::atomic::Ordering::SeqCst),
            }
            let (told, at) = waits.join().unwrap();
            println!("{how}: heard of after {:?}", at - since);
            assert!(told.contains(says) && at - since < Duration::from_millis(150), "{how}: {told} {:?}", at - since);
        });
        // It comes when nobody waits for it any more.
        change(|now| now.parts.push(button("Skip", 200)));
        sleep(Duration::from_millis(100));
        assert_eq!(change(|now| std::mem::take(&mut now.got)), [""; 0], "{how}");
        change(|now| now.parts.truncate(3));
        desk.input.lift(None);
        desk.owner.update(|s| s.paused = false).unwrap();
    }
}

#[test]
fn what_no_app_is_named_for_is_waited_for_in_the_one_that_was_in_front() {
    let desk = desk(vec![button("Play", 100)]);
    change(|now| now.keyboard = Some(MAIL));
    // The owner goes to the browser, which shows something of that name too.
    let goes = later(200, |now| {
        now.keyboard = Some(BROWSER);
        let window = Part { pid: BROWSER, inside: 0, ..part("AXWindow", "Shop", (100, 50, 900, 900)) };
        let number = now.parts.len();
        now.parts.extend([window, Part { pid: BROWSER, inside: number, ..button("Skip", 200) }]);
    });
    let comes = later(500, |now| now.parts.push(button("Skip", 300)));
    desk.act(json!({"type": "click", "name": "Skip", "within": 2})).unwrap();
    goes.join().unwrap();
    comes.join().unwrap();
    change(|now| assert_eq!(now.got, ["Mail got AXPress \"Skip\""]));
}

#[test]
fn a_field_in_the_row_of_a_table_on_a_page_is_listed_too() {
    let inside = |inside, one: Part| Part { inside, ..one };
    let desk = desk(vec![
        part("AXWebArea", "Stock", (100, 200, 900, 600)),
        inside(2, part("AXTable", "", (110, 210, 600, 100))),
        inside(3, part("AXRow", "Rice", (110, 210, 600, 30))),
        inside(4, part("AXCell", "", (400, 210, 200, 30))),
        inside(5, part("AXTextField", "Quantity of Rice", (400, 210, 200, 30))),
    ]);
    let list = desk.input.elements.of(Some("Mail"), false).unwrap();
    let told: Vec<_> = list.elements.iter().map(|one| (one.role, one.label.as_str(), one.page)).collect();
    assert_eq!(told, [("row", "Rice", true), ("field", "Quantity of Rice", true)]);
    // Its row is called exactly so, but takes no text.
    let called = |wants| {
        desk.input.elements.named(&super::target(&running("Mail").unwrap(), None).unwrap(), "rice", None, wants)
    };
    assert_eq!(called(Wants::Text).unwrap().called.unwrap().label, "Quantity of Rice");
    assert_eq!(called(Wants::Any).unwrap().called.unwrap().label, "Rice");
}

#[test]
fn the_names_of_a_page_that_has_just_opened_are_waited_for() {
    let bar = || part("AXTextField", "Address and search bar", (200, 100, 300, 20));
    let page = || part("AXWebArea", "Order", (100, 200, 900, 600));
    let field = |label: &str, y| Part { inside: 3, ..part("AXTextField", label, (210, y, 200, 20)) };
    let desk = desk(vec![bar(), page()]);
    // They come one after the other, a while after the page can be seen.
    let comes = |after: u64, part: Part| {
        thread::spawn(move || {
            sleep(Duration::from_millis(after));
            change(|now| now.parts.push(part));
        })
    };
    let coming = [comes(250, field("Name", 300)), comes(280, field("Email", 340))];
    let began = Instant::now();
    let list = desk.input.elements.of_page(Some("Mail")).unwrap();
    let told: Vec<_> = list.elements.iter().filter(|one| one.page).map(|one| one.label.as_str()).collect();
    assert_eq!(told, ["Name", "Email"]);
    assert!(began.elapsed() < Duration::from_millis(800), "{:?}", began.elapsed());
    coming.into_iter().for_each(|one| one.join().unwrap());
    change(|now| now.parts.truncate(3));
    let began = Instant::now();
    assert!(!desk.input.elements.of_page(Some("Mail")).unwrap().elements.iter().any(|one| one.page));
    assert!(began.elapsed() < Duration::from_millis(1500), "a page without any: {:?}", began.elapsed());
}

#[test]
fn what_lies_in_a_page_is_told_apart_from_the_browser_around_it() {
    let page = part("AXWebArea", "Order", (100, 200, 900, 600));
    let name = Part { inside: 3, ..part("AXTextField", "Name", (210, 300, 200, 20)) };
    let desk = desk(vec![part("AXTextField", "Address and search bar", (200, 100, 300, 20)), page, name]);
    let list = desk.input.elements.of(Some("Mail"), false).unwrap();
    let told: Vec<_> = list.elements.iter().map(|one| (one.label.as_str(), one.page)).collect();
    assert_eq!(told, [("Address and search bar", false), ("Name", true)]);
}

#[test]
fn the_list_reads_like_the_window_and_leaves_out_what_nobody_can_see_or_use() {
    let toolbar = part("AXToolbar", "", (100, 50, 900, 40));
    let area = part("AXScrollArea", "", (100, 500, 900, 100));
    let below = Part { inside: 7, ..button("Further down", 700) };
    let row = Part { inside: 7, ..part("AXRow", "", (100, 510, 900, 20)) };
    let words = Part {
        inside: 9,
        facts: Facts { value: Some("Letter from Ann".into()), ..part("AXStaticText", "", (110, 510, 90, 20)).facts },
        ..row.clone()
    };
    let mut right = button("Right", 303);
    right.facts.frame.x = 400.0;
    let long = Part { facts: Facts { value: Some("x".repeat(99)), ..field("Notes", 400).facts }, ..field("", 400) };
    let desk = desk(vec![right, button("Left", 306), long, toolbar, button("New", 55), area, below, row, words]);
    change(|now| now.parts[6].inside = 5);
    let list = desk.input.elements.of(Some("Mail"), false).unwrap();
    assert_eq!((list.app.as_str(), list.title.as_str()), ("Mail", "Inbox"));
    let told: Vec<_> = list.elements.iter().map(|e| (e.role, e.label.as_str())).collect();
    let expected =
        [("button", "New"), ("button", "Right"), ("button", "Left"), ("field", "Notes"), ("row", "Letter from Ann")];
    assert_eq!(told, [expected[0], expected[2], expected[1], expected[3], expected[4]]);
    assert_eq!(list.elements[3].value.as_ref().unwrap().len(), 80);
    assert!(desk.input.elements.of(Some("Browser"), false).is_err(), "that app says nothing");
}

#[test]
fn a_covered_window_has_a_picture_in_which_places_can_be_clicked_and_one_that_was_put_away_has_none() {
    let desk = desk(vec![button("Send", 485)]);
    let seen = desk.input.elements.in_picture("Mail").unwrap();
    let place = crate::hub::ScreenGeom { x: 100, y: 50, width: 900, height: 900 };
    assert_eq!((seen.number, seen.place), (1, place));
    // The picture was half as large as the window, whose corner is at (100, 50).
    let click = json!({"type": "click", "x": 75, "y": 225, "w": 450, "h": 450, "window": seen.number, "app": "Mail"});
    desk.does(click, How::Sent, &["Mail got AXPress \"Send\""]);
    change(|now| now.parts[1].minimised = true);
    let no = desk.input.elements.in_picture("Mail").err().unwrap();
    assert!((no.status, no.message.contains("minimised")) == (409, true), "{}", no.message);
    assert_eq!(desk.input.elements.in_picture("Nobody").err().unwrap().status, 409);
}

#[test]
fn tabs_are_listed_alone_without_a_look_at_the_page_and_a_click_switches_to_one() {
    let strip = part("AXTabGroup", "", (100, 50, 900, 40));
    let tab =
        |label: &str, x: i32| Part { inside: 2, can: &["AXPress"], ..part("AXRadioButton", label, (x, 55, 80, 30)) };
    let page = part("AXWebArea", "Mail", (100, 100, 900, 800));
    let link = Part { inside: 5, can: &["AXPress"], ..part("AXRadioButton", "On the page", (200, 200, 80, 30)) };
    let desk = desk(vec![strip, tab("News", 200), tab("Letters", 110), page, link]);
    change(|now| now.parts[3].facts.value = Some("1".into()));
    let tabs = desk.input.elements.of(Some("Mail"), true).unwrap().elements;
    let told: Vec<_> = tabs.iter().map(|e| (e.role, e.label.as_str(), e.focused)).collect();
    assert_eq!(told, [("tab", "Letters", false), ("tab", "News", true)]);
    let named = json!({"type": "click", "name": "letters", "role": "tab", "app": "Mail"});
    let did = desk.act(named).unwrap();
    assert_eq!(did[0].by, By::Background);
    change(|now| assert_eq!(now.got, ["Mail got AXPress \"Letters\""]));
}

#[test]
fn a_menu_that_was_opened_lists_its_items_also_outside_of_the_window() {
    let colour = Part { can: &["AXPress"], ..part("AXPopUpButton", "Colour", (200, 900, 100, 30)) };
    let menu = Part { inside: 2, ..part("AXMenu", "", (200, 930, 100, 90)) };
    let blue = Part { inside: 3, can: &["AXPress"], ..part("AXMenuItem", "Blue", (200, 990, 100, 30)) };
    let desk = desk(vec![colour, menu, blue]);
    let list = desk.input.elements.of(Some("Mail"), false).unwrap().elements;
    let told: Vec<_> = list.iter().map(|e| (e.role, e.label.as_str())).collect();
    assert_eq!(told, [("menu", "Colour"), ("menuitem", "Blue")]);
    desk.does(json!({"type": "click", "element": list[1].id}), How::Sent, &["Mail got AXPress \"Blue\""]);
}

#[test]
fn an_open_menu_stays_open_until_something_is_chosen_also_while_the_owner_works() {
    let colour = Part { can: &["AXPress"], ..part("AXPopUpButton", "Colour", (200, 900, 100, 30)) };
    let menu = Part { inside: 2, ..part("AXMenu", "", (200, 930, 100, 90)) };
    let blue = Part { inside: 3, can: &["AXPress"], ..part("AXMenuItem", "Blue", (200, 990, 100, 30)) };
    let desk = desk(vec![colour, menu, blue]);
    let opens = |now: &mut Desktop| (now.keyboard, now.menu_open) = (Some(MAIL), true);
    change(|now| now.next = Some(Box::new(opens)));
    desk.act(at(205, 905)).unwrap();
    std::thread::sleep(Duration::from_millis(120));
    let blue = desk.input.elements.of(Some("Mail"), false).unwrap().elements[1].id;
    change(|now| {
        assert_eq!((now.keyboard, now.apps[0].0.pid), (Some(MAIL), BROWSER), "nobody closed it");
        now.got.clear();
        now.owner_busy = true;
        now.next = Some(Box::new(|now| (now.keyboard, now.menu_open) = (Some(BROWSER), false)));
    });
    let choose = json!({"type": "click", "element": blue, "mode": "background"});
    desk.does(choose, How::Sent, &["Mail got AXPress \"Blue\""]);
}

#[test]
fn a_menu_that_hangs_on_nothing_in_the_window_is_listed_too() {
    let menu = Part { inside: 0, ..part("AXMenu", "", (200, 930, 100, 90)) };
    let rename = Part { inside: 3, can: &["AXPress"], ..part("AXMenuItem", "Rename", (200, 990, 100, 30)) };
    let desk = desk(vec![button("Send", 100), menu, rename]);
    let list = desk.input.elements.of(Some("Mail"), false).unwrap().elements;
    let told: Vec<_> = list.iter().map(|e| (e.role, e.label.as_str())).collect();
    assert_eq!(told, [("button", "Send"), ("menuitem", "Rename")]);
    assert_eq!(desk.input.elements.of(Some("Mail"), true).unwrap().elements.len(), 0, "a menu is no tab");
}

#[test]
fn a_scroll_moves_the_bar_of_the_area_there_and_without_a_place_that_of_the_whole_window() {
    let area = part("AXScrollArea", "", (100, 100, 900, 800));
    let bar = Part {
        inside: 2,
        sets: &["AXValue"],
        facts: Facts { value: Some("0".into()), ..part("AXScrollBar", "", (990, 100, 10, 800)).facts },
        ..Part::default()
    };
    let inner = Part { inside: 2, ..part("AXGroup", "", (100, 100, 890, 2800)) };
    let desk = desk(vec![area, Part { pid: MAIL, ..bar }, inner]);
    for body in [
        json!({"type": "scroll", "x": 200, "y": 200, "dy": 5, "app": "Mail"}),
        json!({"type": "scroll", "dy": 5, "app": "Mail"}),
    ] {
        let did = desk.act(body).unwrap();
        assert_eq!(did, [Outcome::of(By::Background, How::Done)]);
    }
    change(|now| assert_eq!(now.parts[3].facts.value.as_deref(), Some("0.2")));
    desk.owner_is_undisturbed();
}

/// An area with something in it that is this high, and its bar, which becomes the number `i` + 2.
fn area(i: usize, label: &str, (x, y, w, h): (i32, i32, i32, i32), inside: i32) -> [Part; 3] {
    let facts = Facts { value: Some("0".into()), ..part("AXScrollBar", label, (x + w - 10, y, 10, h)).facts };
    let text = Part { inside: i, ..part("AXTextArea", "", (x, y, w - 10, inside)) };
    [part("AXScrollArea", label, (x, y, w, h)), Part { inside: i, sets: &["AXValue"], facts, ..text.clone() }, text]
}

/// Folders on the left, letters in the middle, and the letter that is open on the right. A drawing covers the middle
/// of the window, and the notes at its foot are larger than anything else but have no more to show.
fn mail() -> Desk {
    let folders = area(2, "Folders", (100, 50, 200, 500), 900);
    let letters = area(5, "Letters", (300, 50, 300, 300), 9000);
    let letter = area(8, "Letter", (600, 50, 400, 500), 2000);
    let notes = area(11, "Notes", (100, 550, 900, 400), 400);
    let drawing = part("AXImage", "Drawing", (400, 400, 200, 150));
    let parts = [folders, letters, letter, notes].into_iter().flatten().chain([drawing]);
    desk(parts.collect())
}

/// "Scroll down", and which area that moved.
fn scrolled(desk: &Desk, more: Json) -> String {
    let mut scroll = json!({"type": "scroll", "dy": 2, "app": "Mail"});
    scroll.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    let did = desk.act(scroll).unwrap();
    assert_eq!(did.len(), 1);
    change(|now| std::mem::take(&mut now.got)).join(", ")
}

#[test]
fn scroll_down_without_a_place_moves_what_a_person_means() {
    let desk = mail();
    let moved = |desk: &Desk| scrolled(desk, json!({})).split('"').nth(1).unwrap_or_default().to_string();
    assert_eq!(moved(&desk), "Letter", "the largest that has more to show; the pointer is over the browser");
    change(|now| now.parts[7].facts.focused = true);
    assert_eq!(moved(&desk), "Letters", "the one with the keyboard");
    change(|now| (now.apps[0].1, now.cursor) = (1000..2020, (150, 300)));
    assert_eq!(moved(&desk), "Folders", "the one under the pointer");
    change(|now| now.cursor = (150, 700));
    assert_eq!(moved(&desk), "Letters", "what is under the pointer has no more to show");
    change(|now| (now.parts[7].facts.focused, now.cursor) = (false, (450, 450)));
    assert_eq!(moved(&desk), "Letter", "a drawing does not scroll");
}

#[test]
fn the_real_mouse_scrolls_the_same_area() {
    let desk = mail();
    let seen = Arc::new(std::sync::Mutex::new((0, 0)));
    let at = |more: Json| {
        let seen = seen.clone();
        let to = seen.clone();
        change(|now| now.next = Some(Box::new(move |now| *lock(&to) = now.cursor)));
        assert_eq!(scrolled(&desk, more), "Mail got scroll 0 2");
        *lock(&seen)
    };
    assert_eq!(at(json!({"mode": "mouse"})), (800, 300), "the middle of the letter");
    change(|now| (now.apps[0].1, now.cursor) = (1000..2020, (150, 300)));
    assert_eq!(at(json!({"mode": "mouse"})), (150, 300), "where the pointer is");
    // An app that draws itself tells of no area, so the pointer says it.
    change(|now| now.parts[1].kind = Some(Kind::Canvas));
    assert_eq!(at(json!({})), (150, 300));
    change(|now| (now.apps[0].1, now.cursor) = (0..2020, (333, 444)));
    change(|now| now.apps.sort_by_key(|(app, _)| app.pid));
    assert_eq!(at(json!({})), (550, 500), "the middle, as nothing else is known");
}

#[test]
fn in_a_browser_the_page_is_meant_and_nobody_looks_through_it() {
    let [list, bar, rows] = area(2, "Tabs", (100, 50, 600, 900), 3000);
    let page = part("AXWebArea", "Page", (700, 50, 300, 900));
    let below = |i: i32| Part { inside: 5, ..part("AXGroup", "", (700, 60 + i * 60, 300, 50)) };
    let desk = desk([list, bar, rows, page].into_iter().chain((0..40).map(below)).collect());
    change(|now| now.parts[1].kind = Some(Kind::Safari));
    assert_eq!(scrolled(&desk, json!({})), "Mail got posted scroll 0 2");
    assert_eq!(desk.input.hand.now().x, 850.0);
}

#[test]
fn an_area_that_does_not_say_how_much_it_holds_is_moved_by_the_wheel_alone() {
    let area =
        Part { can: &["AXScrollDownByPage", "AXScrollUpByPage"], ..part("AXScrollArea", "Log", (100, 100, 900, 200)) };
    let facts = Facts { value: Some("0".into()), ..part("AXScrollBar", "", (990, 100, 10, 200)).facts };
    let desk = desk(vec![area, Part { inside: 2, sets: &["AXValue"], facts, ..part("", "", (0, 0, 0, 0)) }]);
    // A page that an app says it did not turn may have been turned, and the wheel would come on top of it.
    let scroll = |dy: i32| json!({"type": "scroll", "x": 200, "y": 100, "dy": dy, "app": "Mail"});
    desk.does(scroll(2), How::Sent, &["Mail got posted scroll 0 2"]);
    desk.does(scroll(-10), How::Sent, &["Mail got posted scroll 0 -10"]);
}

#[test]
fn an_area_that_only_the_wheel_moves_gets_one_for_itself_and_shows_by_its_bar_that_it_moved() {
    let area = part("AXScrollArea", "Log", (100, 100, 900, 200));
    let facts = Facts { value: Some("0".into()), ..part("AXScrollBar", "", (990, 100, 10, 200)).facts };
    let desk = desk(vec![area, Part { inside: 2, facts, ..part("", "", (0, 0, 0, 0)) }]);
    let scroll = json!({"type": "scroll", "x": 200, "y": 100, "dy": 2, "app": "Mail"});
    change(|now| now.next = Some(Box::new(|now| now.parts[3].facts.value = Some("0.3".into()))));
    desk.does(scroll.clone(), How::Done, &["Mail got posted scroll 0 2"]);
    // It was at its end, or it does not listen: nobody can say.
    desk.does(scroll, How::Sent, &["Mail got posted scroll 0 2"]);
}

#[test]
fn a_right_click_goes_to_the_window_as_one_unless_the_owner_is_at_work() {
    let list = part("AXTable", "Letters", (100, 100, 900, 800));
    let row = Part { inside: 2, sets: &["AXSelected"], ..part("AXRow", "Letter 1", (100, 100, 900, 20)) };
    let desk = desk(vec![list, row]);
    let mut right = at(150, 110);
    right["button"] = "right".into();
    desk.does(right.clone(), How::Sent, &["Mail got posted Right click 1 at 150 110"]);
    // Its menu would lie over what they work on and take their keys.
    change(|now| now.owner_busy = true);
    right["mode"] = "background".into();
    desk.refuses(right, "works in the background");
}

#[test]
fn a_scroll_or_a_drag_with_a_key_held_is_no_plain_one() {
    let area = part("AXScrollArea", "Map", (100, 100, 900, 200));
    let facts = Facts { value: Some("0".into()), ..part("AXScrollBar", "", (990, 100, 10, 200)).facts };
    let desk = desk(vec![area, Part { inside: 2, sets: &["AXValue"], facts, ..part("", "", (0, 0, 0, 0)) }]);
    let zoom = json!({"type": "scroll", "x": 200, "y": 100, "dy": 1, "modifiers": ["cmd"], "app": "Mail"});
    desk.needs_the_mouse(zoom, "with a key held");
}

#[test]
fn a_slider_is_dragged_by_its_value() {
    let range = Part { sets: &["AXValue"], ..part("AXSlider", "Volume", (100, 200, 300, 20)) };
    let desk = desk(vec![range]);
    let drag = json!({"type": "drag", "from": [2, 106], "to": [100, 106], "app": "Mail"});
    desk.does(drag, How::Done, &["Mail got AXValue=50 in \"Volume\""]);
}

#[test]
fn an_app_that_comes_forward_by_itself_goes_back_behind_the_owners() {
    let desk = desk(vec![Part { pushy: true, ..button("Reply", 100) }]);
    desk.does(at(205, 105), How::Sent, &["Mail got AXPress \"Reply\""]);
    // Unless the owner may have gone there.
    change(|now| now.next = Some(Box::new(|now| now.pressed[1] += 1)));
    desk.act(at(205, 105)).unwrap();
    std::thread::sleep(Duration::from_millis(120));
    change(|now| assert_eq!(now.keyboard, Some(MAIL)));
}

#[test]
fn the_bar_is_told_where_the_hand_goes_and_that_it_rests() {
    let desk = desk(vec![button("Send", 100)]);
    let hand = desk.input.hand.clone();
    let told = Arc::new(std::sync::Mutex::new(News::default()));
    let seen = (hand.clone(), told.clone());
    change(|now| now.next = Some(Box::new(move |_| *lock(&seen.1) = seen.0.now())));
    desk.act(at(205, 105)).unwrap();
    let news = lock(&told).clone();
    assert_eq!((news.seq, news.x, news.doing, news.app.as_str()), (1, 205.0, Doing::Click, "Mail"), "before the click");
    assert_eq!((hand.now().seq, hand.now().doing), (2, Doing::Still));
}

#[test]
fn eyelines_own_bar_is_out_of_reach_in_the_background_too() {
    let desk = desk(vec![button("Allow", 100)]);
    change(|now| now.apps[1].0.bundle_id = Some("dev.eyeline.bar".into()));
    for body in [
        at(205, 105),
        json!({"type": "key", "key": "enter", "app": "Mail"}),
        json!({"type": "type", "text": "y", "app": "Mail"}),
        json!({"type": "click", "name": "Allow", "app": "Mail"}),
    ] {
        desk.refuses(body, "Eyeline's own bar");
    }
    assert!(desk.input.elements.of(Some("Mail"), false).is_err());
    // Nor is it what a request means that names no app.
    change(|now| now.keyboard = Some(MAIL));
    let error = desk.act(json!({"type": "click", "name": "Allow"})).unwrap_err();
    assert!(error.contains("Eyeline's own bar"), "{error}");
}

/// The same desktop on a system that sends no event to an app that is not in front.
fn desk_like_windows(parts: Vec<Part>) -> Desk {
    let desk = desk(parts);
    change(|now| now.like_windows = true);
    desk
}

#[test]
fn where_no_key_can_be_sent_a_field_is_written_whole_and_the_rest_waits_for_the_front() {
    let page_field = Part { sets: &["AXFocused", "AXValue"], ..field("Search", 200) };
    let desk = desk_like_windows(vec![field("To", 100), page_field]);
    desk.does(at(210, 110), How::Done, &["Mail got AXFocused=true in \"To\""]);
    desk.does(json!({"type": "type", "text": "Ann"}), How::Done, &["Mail got AXSelectedText=\"Ann\" in \"To\""]);
    let whole = json!({"type": "type", "text": "tea", "element": 4, "app": "Mail"});
    let error = desk.act(whole).unwrap_err();
    assert!(error.contains("not known"), "nobody has listed it yet: {error}");
    desk.does(at(210, 210), How::Done, &["Mail got AXFocused=true in \"Search\""]);
    desk.does(json!({"type": "type", "text": "tea"}), How::Sent, &["Mail got AXValue=\"tea\" in \"Search\""]);
    // A line break in a field of one line is the Return key.
    desk.needs_the_mouse(json!({"type": "type", "text": "tea\n"}), "only in front");
    desk.needs_the_mouse(json!({"type": "key", "key": "enter"}), "only in front");
}

#[test]
fn a_text_goes_on_in_the_field_that_the_first_part_was_typed_into() {
    let desk = desk_like_windows(vec![field("To", 100), field("Subject", 200)]);
    let shown = desk.input.elements.of(Some("Mail"), false).ok().unwrap().elements;
    let subject = shown.iter().find(|e| e.label == "Subject").unwrap().id;
    let typed = |text: &str, more: Json| {
        let mut body = json!({"type": "type", "text": text, "app": "Mail", "mode": "background"});
        body.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        desk.act(body)
    };
    assert!(typed("a", json!({"element": subject})).is_ok());
    assert!(typed("b", json!({})).is_ok(), "nobody has to name it again");
    change(|now| assert_eq!(now.parts[3].facts.value.as_deref(), Some("ab")));
    desk.owner_is_undisturbed();
}

#[test]
fn the_field_that_was_clicked_in_the_background_gets_the_real_keys() {
    let desk = desk_like_windows(vec![field("To", 100), field("Subject", 200)]);
    desk.does(at(210, 210), How::Done, &["Mail got AXFocused=true in \"Subject\""]);
    let did = desk.act(json!({"type": "key", "key": "enter"})).unwrap();
    assert_eq!(did, [Outcome::of(By::Mouse, How::Sent)]);
    let got = change(|now| std::mem::take(&mut now.got));
    assert_eq!(got.first().map(String::as_str), Some("\"Subject\" has the keyboard"), "{got:?}");
    assert!(got.last().is_some_and(|last| last.starts_with("Mail got")), "{got:?}");
    desk.owner_is_undisturbed();
}

#[test]
fn copy_and_select_all_go_with_ctrl_where_the_system_has_it_so() {
    let mut to = field("To", 100);
    to.sets = &["AXFocused", "AXSelectedText", "AXValue", "AXSelectedTextRange"];
    (to.facts.value, to.facts.focused) = (Some("Ann".into()), true);
    let desk = desk_like_windows(vec![to]);
    let key = |key: &str, held: &str| json!({"type": "key", "key": key, "modifiers": [held], "app": "Mail"});
    desk.does(key("a", "ctrl"), How::Done, &["Mail got AXSelectedTextRange=0+3 in \"To\""]);
    desk.does(key("c", "ctrl"), How::Done, &["copied \"Ann\""]);
    desk.needs_the_mouse(key("a", "meta"), "only in front");
}

#[test]
fn a_list_scrolls_by_itself_where_no_area_lies_around_it() {
    let [mut list, bar, text] = area(2, "Letters", (100, 50, 300, 300), 9000);
    list.facts.role = "AXList".into();
    let desk = desk_like_windows(vec![list, bar, text]);
    assert!(scrolled(&desk, json!({})).contains("in \"Letters\""));
    desk.owner_is_undisturbed();
}

#[test]
fn a_click_that_no_control_takes_is_never_sent_where_it_cannot_arrive() {
    let plain = part("AXButton", "Old", (200, 100, 100, 30));
    let desk = desk_like_windows(vec![plain, button("New", 200)]);
    desk.needs_the_mouse(at(210, 110), "no control there that works in the background");
    let mut right = at(210, 210);
    right["button"] = "right".into();
    desk.needs_the_mouse(right, "no control there that works in the background");
    desk.does(at(210, 210), How::Sent, &["Mail got AXPress \"New\""]);
}

#[test]
fn the_menus_that_a_window_shows_are_listed_as_menus() {
    let bar = part("AXMenuBar", "", (100, 50, 900, 20));
    let file = Part { inside: 2, can: &["AXPress"], ..part("AXMenuItem", "File", (110, 50, 40, 20)) };
    let desk = desk_like_windows(vec![bar, file]);
    let shown = desk.input.elements.of(Some("Mail"), false).ok().unwrap().elements;
    assert_eq!(shown.iter().map(|e| (e.role, e.label.as_str())).collect::<Vec<_>>(), [("menu", "File")]);
}

#[test]
fn an_app_that_the_system_keeps_to_itself_says_so_before_anything_is_tried() {
    let desk = desk_like_windows(vec![button("Send", 100)]);
    change(|now| (now.as_administrator, now.owner_busy) = (Some(MAIL), true));
    desk.refuses(at(205, 105), "Mail runs as administrator");
    desk.refuses(json!({"type": "type", "text": "a", "app": "Mail"}), "Mail runs as administrator");
    let told = desk.input.elements.of(Some("Mail"), false).err().unwrap();
    assert_eq!((told.status, told.message.as_str()), (409, "Mail runs as administrator"));
    // It can be seen all the same.
    assert!(desk.input.elements.in_picture("Mail").is_ok());
}

#[test]
fn the_list_of_an_open_box_is_listed_with_the_box_and_a_closed_one_is_not() {
    let colour = Part { can: &["AXPress"], is_open: true, ..part("AXComboBox", "Colour", (200, 900, 100, 30)) };
    // The list reaches out of the window.
    let list = Part { inside: 2, ..part("AXList", "", (200, 930, 100, 90)) };
    let row = |label, y| Part { inside: 3, sets: &["AXSelected"], ..part("AXRow", label, (200, y, 100, 30)) };
    let desk = desk_like_windows(vec![colour, list, row("Red", 930), row("Green", 960)]);
    let shown = || -> Vec<_> {
        let all = desk.input.elements.of(Some("Mail"), false).ok().unwrap().elements;
        all.into_iter().map(|e| (e.role, e.label, e.id)).collect()
    };
    let all = shown();
    let names: Vec<_> = all.iter().map(|(role, label, _)| (*role, label.as_str())).collect();
    assert_eq!(names, [("combobox", "Colour"), ("row", "Red"), ("row", "Green")]);
    let green = json!({"type": "click", "element": all[2].2, "app": "Mail"});
    desk.does(green, How::Done, &["Mail got AXSelected=true in \"Green\""]);
    change(|now| now.parts[2].is_open = false);
    assert_eq!(shown().len(), 1);
}

#[test]
fn an_app_that_is_slow_to_answer_is_told_of_in_part_and_not_waited_for() {
    let desk = desk((0..60).map(|i| button(&format!("{i}"), 60 + i * 10)).collect());
    let shown = || desk.input.elements.of(Some("Mail"), false).ok().unwrap();
    assert!(!shown().is_partial && shown().elements.len() == 60);
    change(|now| now.slow = Duration::from_millis(20));
    let began = Instant::now();
    let part = shown();
    assert!(part.is_partial && !part.elements.is_empty() && part.elements.len() < 60);
    assert!(began.elapsed() < Duration::from_secs(1), "{:?}", began.elapsed());
}

#[test]
fn a_choice_is_typed_into_its_box_and_one_that_is_not_there_is_named_with_those_that_are() {
    let colour = Part {
        choices: &["Red", "Dark green"],
        can: &["AXPress"],
        ..part("AXPopUpButton", "Colour", (200, 100, 100, 30))
    };
    let desk = desk_like_windows(vec![colour]);
    let shown = desk.input.elements.of(Some("Mail"), false).ok().unwrap().elements;
    assert_eq!(
        (shown[0].role, shown[0].choices.as_slice()),
        ("menu", ["Red".to_string(), "Dark green".into()].as_slice())
    );
    assert!(json!(shown[0]).get("choices").is_some());
    let typed = |text: &str| json!({"type": "type", "text": text, "element": shown[0].id, "app": "Mail"});
    desk.does(typed(" dark GREEN "), How::Done, &["Mail got choice 1 in \"Colour\""]);
    desk.refuses(typed("Green"), "\"Colour\" has no \"Green\"; it offers Red, Dark green");
    desk.does(at(210, 110), How::Sent, &["Mail got AXPress \"Colour\""]);
}

/// A form in a browser with a box that is closed. Its list is no part of the page, and Return there sends the form.
fn menu_on_a_page() -> Desk {
    let mut menu = Part {
        can: &["AXPress"],
        sets: &["AXFocused"],
        offers: &["Standard", "Vegetarian", "Vegan"],
        ..part("AXPopUpButton", "Menu", (200, 100, 100, 30))
    };
    menu.facts.value = Some("Standard".into());
    let desk = desk(vec![menu]);
    change(|now| now.parts[1].kind = Some(NEW_BROWSER));
    desk
}

fn letters(text: &str) -> Vec<String> {
    text.chars().map(|c| format!("Mail got posted {c}")).collect()
}

#[test]
fn a_choice_on_a_page_is_typed_without_opening_the_box_and_return_never_sends_the_form() {
    let desk = menu_on_a_page();
    let enter = || json!({"type": "key", "key": "enter"});
    let rows = [
        json!([at(210, 110), {"type": "type", "text": "Vegan\n"}, enter()]),
        json!([type_at(210, 110, "Vegan\n"), enter()]),
        json!([{"type": "type", "name": "Menu", "text": "Vegan\n", "app": "Mail"}, enter()]),
    ];
    for row in rows {
        change(|now| {
            let menu = &mut now.parts[2];
            (menu.facts.focused, menu.facts.value, menu.letters) = (false, Some("Standard".into()), String::new());
        });
        let did = desk.act(row.clone()).unwrap();
        assert!(did.iter().all(|did| did.by == By::Background), "{row} {did:?} {:?}", change(|now| now.got.clone()));
        let got = change(|now| std::mem::take(&mut now.got));
        assert_eq!(got[0], "Mail got AXFocused=true in \"Menu\"", "{row}");
        assert_eq!(got[1..], letters("Vegan"), "{row}");
        assert_eq!(change(|now| now.parts[2].facts.value.clone()).as_deref(), Some("Vegan"));
        desk.owner_is_undisturbed();
    }
}

#[test]
fn a_choice_that_a_page_does_not_offer_is_told_and_the_rest_is_left_out() {
    let desk = menu_on_a_page();
    let row = json!([at(210, 110), {"type": "type", "text": "Paleo"}, {"type": "key", "key": "tab"}]);
    let why = desk.act(row).unwrap_err();
    assert!(why.contains("\"Menu\" did not go to \"Paleo\" and holds \"Standard\""), "{why}");
    assert_eq!(change(|now| std::mem::take(&mut now.got))[1..], letters("Paleo"));
}

#[test]
fn a_box_on_a_page_opens_for_a_click_alone_and_takes_return_while_it_is_open() {
    let desk = menu_on_a_page();
    desk.does(at(210, 110), How::Sent, &["Mail got AXPress \"Menu\""]);
    change(|now| {
        now.parts[2].facts.focused = true;
        now.parts.push(Part { inside: 0, ..part("AXMenu", "", (200, 130, 100, 90)) });
    });
    desk.does(json!({"type": "key", "key": "enter"}), How::Sent, &["Mail got posted enter"]);
}

#[test]
fn an_app_that_opens_with_a_new_document_gets_no_second_one() {
    let presses = |title: &str, had_window: bool, steps: Json| {
        let desk = desk(vec![field("Text", 100)]);
        change(|now| {
            now.parts[1].facts.label = title.into();
            if !had_window {
                now.apps.iter_mut().filter(|(app, _)| app.pid == MAIL).for_each(|(_, places)| *places = 0..0);
            }
        });
        desk.act(steps).unwrap();
        change(|now| now.got.iter().filter(|got| got.ends_with("+n")).count())
    };
    let opens = json!({"type": "open_app", "app": "Mail", "front": true});
    let new = json!({"type": "key", "key": "n", "modifiers": ["meta"], "app": "Mail"});
    assert_eq!(presses("Untitled", false, json!([opens, {"type": "wait", "ms": 1}, new])), 0);
    assert_eq!(presses("Untitled 3", true, json!([opens, new])), 1, "that one was there before");
    assert_eq!(presses("Inbox", false, json!([opens, new])), 1, "there it writes a new mail");
    assert_eq!(presses("Untitled", false, json!([opens, new, new])), 1, "they want two");
    assert_eq!(presses("Untitled", false, json!([new])), 1);
}

#[test]
fn a_folder_is_opened_by_what_it_is_called_and_nobody_guesses_which_one_is_meant() {
    let desk = desk(vec![button("Send", 100)]);
    let open = |name: &str| json!({"type": "open", "name": name, "app": "Mail"});
    let opened = |did: Result<Vec<Outcome>, String>| did.map(|_| change(|now| std::mem::take(&mut now.got)));
    let folder = crate::files::tests::DISK[0];
    assert_eq!(opened(desk.act(open("garden plans"))).unwrap(), [format!("Mail got opened {folder}")]);
    desk.refuses(open("Budget"), "several are called so");
    desk.refuses(open("Nowhere"), "no file or folder called \"Nowhere\"");
}

#[test]
fn an_app_in_front_that_keeps_silent_does_not_keep_anybody_from_writing_in_another_one() {
    let desk = desk_like_windows(vec![field("To", 100)]);
    change(|now| now.keeps_silent = true);
    desk.does(at(210, 110), How::Done, &["Mail got AXFocused=true in \"To\""]);
    desk.does(json!({"type": "type", "text": "Ann"}), How::Done, &["Mail got AXSelectedText=\"Ann\" in \"To\""]);
}

#[test]
fn whether_words_stand_in_a_window_is_told_also_for_what_cannot_be_clicked_but_never_for_a_password() {
    let words = Part {
        facts: Facts {
            value: Some("Export finished, 12 MB".into()),
            ..part("AXStaticText", "", (200, 100, 90, 20)).facts
        },
        ..part("AXStaticText", "", (200, 100, 90, 20))
    };
    let mut secret = field("Password", 200);
    (secret.facts.subrole, secret.facts.value) = ("AXSecureTextField".into(), Some("hunter2".into()));
    let desk = desk(vec![words, button("Share", 300), secret]);
    let says = |words: &str| desk.input.elements.says("Mail", words).unwrap();
    assert!(says("export FINISHED") && says(" share ") && says("Inbox"), "a text, a button and the title");
    assert!(!says("Exporting") && !says("hunter2"));
    assert!(desk.input.elements.says("Paint", "x").unwrap_err().message.contains("no running app"));
}

#[test]
fn the_eye_hears_what_its_ai_used_and_nothing_of_anybody_else_or_of_a_text() {
    let secret =
        Part { facts: Facts { subrole: "AXSecureTextField".into(), ..field("PIN", 300).facts }, ..field("PIN", 300) };
    let desk = desk(vec![button("Archive", 100), field("Subject", 200), secret]);
    let shown = desk.input.elements.of(Some("Mail"), false).unwrap().elements;
    let id = |label: &str| shown.iter().find(|one| one.label == label).unwrap().id;
    let acts = |session: &str, body: Json| crate::input::tests::act_as(session, &desk.input, &desk.hub, body);
    let click = |id: u64| json!({"type": "click", "element": id, "app": "Mail"});

    acts("eye-1", json!([click(id("Archive")), {"type": "key", "key": "k", "modifiers": ["cmd"], "app": "Mail"}]))
        .unwrap();
    acts("eye-1", json!({"type": "type", "text": "my secret", "app": "Mail", "element": id("Subject")})).unwrap();
    acts("eye-1", at(250, 115)).unwrap();
    acts("eye-1", click(id("PIN"))).unwrap();
    acts("eye-1", click(9999)).unwrap_err();
    // The bar itself, and another program that uses eyeline.
    acts("bar", click(id("Archive"))).unwrap();
    acts("", click(id("Archive"))).unwrap();

    let done = desk.input.hand.done(Duration::from_secs(5));
    assert_eq!(
        serde_json::to_value(&done).unwrap(),
        json!([
            {"doing": "click", "app": "Mail", "role": "button", "label": "Archive", "worked": true},
            {"doing": "key", "app": "Mail", "key": "k", "modifiers": ["meta"], "worked": true},
            {"doing": "type", "app": "Mail", "worked": true},
            {"doing": "click", "app": "Mail", "worked": true},
            {"doing": "click", "app": "Mail", "worked": true},
            {"doing": "click", "app": "Mail", "worked": false},
        ])
    );
    assert!(desk.input.hand.done(Duration::ZERO).is_empty(), "that was before");
}

#[test]
fn a_stop_that_comes_while_an_app_is_asked_about_its_controls_keeps_the_click_away() {
    let row = Part { can: &["AXPress"], ..part("AXButton", "Send", (200, 100, 100, 30)) };
    let desk = desk(vec![row, field("To", 200)]);
    let to_field = json!({"type": "type", "text": "Ann", "name": "To", "app": "Mail"});
    for action in [at(210, 110), json!({"type": "click", "name": "Send", "app": "Mail"}), to_field] {
        change(|now| now.slow = Duration::from_millis(30));
        std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(Duration::from_millis(35));
                desk.input.halt(None);
            });
            let refused = desk.act(action.clone()).unwrap_err();
            assert_eq!(refused, crate::input::STOPPED, "{action}");
        });
        change(|now| now.slow = Duration::ZERO);
        assert!(change(|now| now.got.is_empty()), "{action}");
        desk.input.lift(None);
        desk.act(action).unwrap();
        change(|now| now.got.clear());
    }
}

#[test]
fn a_page_opens_in_the_default_browser_or_in_the_one_that_is_named() {
    let desk = desk(vec![]);
    let page = json!({"type": "open", "url": "https://example.com/a%20b?c=1"});
    desk.does(page.clone(), How::Done, &["Browser got opened https://example.com/a%20b?c=1"]);
    let mut in_mail = page;
    in_mail["app"] = "Mail".into();
    desk.does(in_mail, How::Done, &["Mail got opened https://example.com/a%20b?c=1"]);
}

/// "face" and Return would open facebook.com.
#[test]
fn what_a_browser_completes_in_its_address_field_is_taken_back_before_return() {
    let field = |label: &str| Part { marked: true, ..part("AXTextField", label, (200, 60, 600, 30)) };
    let desk = desk(vec![field("Address and search bar"), field("Search mail")]);
    change(|now| {
        now.parts[1].kind = Some(Kind::Chromium { takes_clicks: true, electron: false });
        now.parts[2].facts.focused = true;
        now.parts[2..].iter_mut().for_each(|field| field.facts.value = Some("facebook.com".into()));
    });
    let typed = json!({"type": "type", "text": "fa\n", "app": "Mail"});
    let got = ["Mail got posted f", "Mail got posted a", "Mail got posted delete", "Mail got posted enter"];
    desk.does(typed.clone(), How::Sent, &got);
    // Nothing was typed before this Return, and in any other field it would delete what they wrote.
    desk.does(json!({"type": "type", "text": "\n", "app": "Mail"}), How::Sent, &got[3..]);
    change(|now| (now.parts[2].facts.focused, now.parts[3].facts.focused) = (false, true));
    desk.does(typed, How::Sent, &[got[0], got[1], got[3]]);
}

#[test]
fn an_address_takes_the_place_of_the_old_one_and_a_form_keeps_what_it_holds() {
    // By keys, by a new value, and as on Windows and Linux.
    let sets: [&'static [&'static str]; 2] =
        [&["AXFocused", "AXSelectedTextRange"], &["AXFocused", "AXSelectedTextRange", "AXValue"]];
    for (sets, like_windows) in [(sets[0], false), (sets[1], false), (sets[1], true)] {
        let bar = Part { sets, ..part("AXTextField", "Address and search bar", (200, 60, 600, 30)) };
        let page = part("AXWebArea", "Order", (100, 200, 900, 600));
        let form = Part { sets, inside: 3, ..part("AXTextField", "Email address", (200, 260, 600, 30)) };
        let desk = desk(vec![bar, page, form]);
        change(|now| {
            now.like_windows = like_windows;
            now.parts[1].kind = Some(Kind::Chromium { takes_clicks: true, electron: false });
            now.parts[2].facts.value = Some("old.com/b".into());
            now.parts[4].facts.value = Some("ann".into());
        });
        let typed = |name: &str| json!({"type": "type", "name": name, "text": "x.y", "app": "Mail"});
        let _ = desk.act(typed("Address and search bar"));
        let _ = desk.act(typed("Email address"));
        let (bar, form, got) =
            change(|now| (now.parts[2].facts.value.clone(), now.parts[4].facts.value.clone(), now.got.clone()));
        let marked: Vec<_> = got.iter().filter(|got| got.contains("AXSelectedTextRange=")).collect();
        assert_eq!(marked, ["Mail got AXSelectedTextRange=0+9 in \"Address and search bar\""], "{got:?}");
        // Keys leave no trace on the made-up screen.
        if sets.len() == 3 {
            assert_eq!((bar.as_deref(), form.as_deref()), (Some("x.y"), Some("annx.y")), "{got:?}");
        }
    }
}

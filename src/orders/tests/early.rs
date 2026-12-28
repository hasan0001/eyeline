//! What is pressed in the first short pause, and what waits until the sentence is over.

use super::super::small::Kept;
use super::super::{named, steps, understood};
use super::press::page;
use super::*;
use crate::input::{Do, Mode, Step, Which};
use crate::quiet::elements::Window;
use record::Seen;
use std::sync::LazyLock;

fn window(app: &str, controls: &[&str]) -> Window {
    let mut elements = page(controls);
    elements.iter_mut().zip(1..).for_each(|(one, id)| one.id = id);
    let frame = crate::quiet::Rect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 };
    Window { app: app.into(), number: 1, title: app.into(), frame, elements, is_partial: false }
}

static KEPT: LazyLock<Kept> = LazyLock::new(Kept::default);

fn answer(text: &str, is_over: bool, look: impl Fn() -> Window) -> Reading {
    let world = Told { apps: &[], ..told("Program", false) };
    understood(text, is_over, true, &world, &mut || Some(look()), &Routines::default(), &KEPT)
}

/// The name of what is pressed before they have finished.
fn early(text: &str, screen: &[&str]) -> Option<String> {
    match answer(text, false, || window("Garden club", screen)) {
        Reading::Known(known) => Some(known.early.expect("a press").0),
        _ => None,
    }
}

#[rustfmt::skip]
const CLUB: &[&str] = &[
    "button Back", "field Search", "tab Dashboard", "tab Members, 48", "tab Calendar", "link Photos of the summer fair",     "button Play tour", "link Compost Heap How to build one that does not smell", "row Lena Moor, Seeds for spring, 9:12",
    "row Drafts 3", "row rota.pdf", "button Save", "button Save as", "button Send reply", "button Delete club", "button Start recording",
    "button Print", "button Confirm", "checkbox Newsletter", "button Quick add", "button Archive", "button Settings", "button Settings of the printer",
];

#[test]
fn what_is_called_by_its_name_is_pressed_in_the_first_pause() {
    for (text, name) in [
        ("Open the dashboard.", "Dashboard"),
        ("Yo, Eyeline, I needed to go to the dashboard", "Dashboard"),
        ("Alright, can you click on calendar please", "Calendar"),
        ("Show me the members.", "Members, 48"),
        ("Open the drafts.", "Drafts 3"),
        ("Go to the compost heap", "Compost Heap How to build one that does not smell"),
        ("Open the rota.", "rota.pdf"),
    ] {
        assert_eq!(early(text, CLUB).as_deref(), Some(name), "{text}");
    }
}

/// Each of them is something else with a word or two more, or a press that could not be taken back.
#[test]
fn what_can_still_change_waits_for_the_end() {
    for text in [
        // Two have it in their name.
        "Open the settings.",
        // The sentence is not over.
        "Open the dashboard of",
        "Go to the calendar and",
        "Show me the calendar for my",
        "Open the calendar, um",
        // A part of a name, a new one, and several steps.
        "Open the summer.",
        "Open Lena's.",
        "Open a calendar.",
        "Open a new calendar.",
        "Open the calendar and go to the members.",
        "Go to the calendar, no, the dashboard.",
        // Talk that begins like an order, or has only the name.
        "The dashboard",
        "Dashboard is what they call it.",
        "Put it on the calendar.",
        // It sends, deletes, records, prints, agrees or saves.
        "Click on send reply.",
        "Click on delete club.",
        "Click on start recording.",
        "Click on print.",
        "Press confirm.",
        "Click on save.",
        "Click on archive.",
        "Click on newsletter.",
        "Click on quick add.",
        "Play it.",
    ] {
        assert_eq!(early(text, CLUB), None, "{text}");
    }
    let partial = || Window { is_partial: true, ..window("Garden club", CLUB) };
    assert!(matches!(answer("Open the dashboard.", false, partial), Reading::More), "more may be on the screen");
}

/// The names fit in all of them, and only one rule holds each of them back.
#[test]
fn what_the_models_are_not_sure_of_waits_for_the_end() {
    // Nobody watches a calendar, so the model that finds the control says less than 97 %.
    for text in ["Watch the calendar", "Run the dashboard", "Watch the compost heap"] {
        assert_eq!(early(text, CLUB), None, "{text}");
    }
    // Here somebody can also want to have it looked up, and the model that cuts a sentence into steps takes it for that.
    let screen = ["link Home", "link Terms of service", "link Ideas for the summer fair", "tab Calendar"];
    for name in ["the terms of service", "the ideas for the summer fair"] {
        assert_eq!(early(&format!("Get me {name}"), &screen), None, "{name}");
        assert!(early(&format!("Go to {name}"), &screen).is_some(), "{name}");
    }
}

/// A button that nobody here knows waits for the end, and so does what an app lists if its name says that something is done.
#[test]
fn only_what_shows_something_is_pressed_before_the_end() {
    #[rustfmt::skip]
    let does = [
        "Start Streaming", "Go live", "Start sharing", "Start broadcast", "Start video", "Start meeting", "Decline", "Reject", "Deny",
        "Connect", "Disconnect", "Forget this network", "Wipe", "Unpair", "Sell", "Place bid", "Bid", "Redeem", "Enroll", "Vote",
        "Retweet", "Repost", "Reboot", "Sleep", "Commit", "Push", "Restore", "Revert", "Dial", "Take photo", "Start exam", "Start",
    ];
    let first = |name: &str, role: &str| {
        early(&format!("Click on {}", name.to_lowercase()), &["link Home", &format!("{role} {name}")])
    };
    for name in does {
        for role in ["button", "menuitem", "menu", "link"] {
            assert_eq!(first(name, role), None, "{role} {name}");
        }
    }
    for name in ["Factory defaults", "Compost heap", "Dark"] {
        assert_eq!(first(name, "button"), None, "{name}");
    }
    assert_eq!(early("Open the factory defaults", &["link Home", "button Factory defaults"]), None);
    assert_eq!(early("Click on dark", &["radio Light", "radio Dark"]), None, "it changes something");
    for (name, role) in [
        ("Settings", "button"),
        ("Calendar", "menuitem"),
        ("Dashboard", "tab"),
        ("Compost heap", "link"),
        ("Soil", "menu"),
    ] {
        assert_eq!(first(name, role).as_deref(), Some(name), "{role} {name}");
    }
}

/// The eye reads the name once more before the engine does, and "next step" alone is an order that it knows.
#[test]
fn a_name_that_sounds_like_an_order_of_the_eye_waits_for_the_end() {
    let screen = ["link Home", "link Next steps", "link New tab groups", "tab Calendar"];
    for text in ["Go to next steps", "Open new tab groups"] {
        assert_eq!(early(text, &screen), None, "{text}");
    }
    assert_eq!(early("Go to the next steps", &screen).as_deref(), Some("Next steps"));
}

#[test]
fn what_starts_to_record_is_left_to_the_ai() {
    let all = page(&["button Start recording", "button New Recording (R)", "row Recording 4", "button Play recording"]);
    let may = |at: usize| named::may_press(&words::split("Do it"), &all, at);
    assert_eq!([0, 1, 2, 3].map(may), [false, false, true, true]);
}

#[test]
fn how_they_lead_to_an_order_does_not_make_it_less_clear() {
    for before in ["", "Yo, Eyeline, I needed to ", "Alright, I need you to ", "Okay so can you please "] {
        let text = format!("{before}open the seeds.");
        let Reading::Known(known) = answer(&text, true, || window("Garden club", CLUB)) else { panic!("{text}") };
        assert_eq!(known.done, "clicked “Lena Moor, Seeds for spring, 9:12”", "{text}");
    }
}

#[test]
fn the_end_of_a_name_that_comes_later_asks_for_nothing_new() {
    let ends = |text: &str, name: &str| named::ends(&words::split(text), name);
    for (text, name) in [
        ("folder", "Junk 6"),
        ("section please.", "Garden"),
        ("Moor.", "Lena Moor, Seeds for spring"),
        ("settings", "Bluetooth"),
        ("ones", "Older"),
        ("the members", "Members, 48"),
    ] {
        assert!(ends(text, name), "{text}");
    }
    for (text, name) in [
        ("and the folder", "Junk 6"),
        ("of the printer", "Settings"),
        ("for my mail", "Settings"),
        ("new mail", "Inbox"),
        ("full screen", "Films"),
        ("next page", "Next page"),
        ("more", "Show more"),
        ("tour", "Play"),
        ("play", "Play tour"),
        ("view the list", "Junk 6"),
        ("please", "Junk 6"),
        ("", "Junk 6"),
    ] {
        assert!(!ends(text, name), "{text}");
    }
}

/// What the eyes do with the answers: they count the words that are dealt with, and ask again for those that are left.
struct Eye {
    orders: Orders,
    app: String,
    read: usize,
    did: Vec<String>,
    asks_ai: bool,
}

impl Eye {
    fn new(app: &str) -> Eye {
        let orders = Orders { small: KEPT.clone(), ..Orders::default() };
        Eye { orders, app: app.into(), read: 0, did: Vec::new(), asks_ai: false }
    }

    fn ask(&self, text: &str, is_over: bool, screen: &[&str]) -> Reading {
        let asked = Asked { text: text.into(), front: None, is_over, presses: true, flows: false };
        let world = Told { apps: &[], ..told("Program", false) };
        self.orders.reads(&asked, &world, &mut || Some(window(&self.app, screen)))
    }

    /// They pause after these words, or that was all.
    fn hears(&mut self, text: &str, is_over: bool, screen: &[&str]) {
        while !self.asks_ai {
            let words = words::split(text);
            let Some(left) = words.get(self.read).map(|word| &text[word.from..]) else { return };
            let known = match self.ask(left, is_over, screen) {
                Reading::Known(known) => known,
                Reading::More if !is_over => return,
                _ => return self.asks_ai = true,
            };
            let label = |id: &Value| page(screen)[id.as_u64().unwrap() as usize - 1].label.trim().to_string();
            let what = |step: &Value| step.get("element").map_or(step["type"].to_string(), label);
            self.did.extend(known.steps.iter().filter(|step| step["type"] != "wait").map(what));
            let left = &left[known.rest..];
            let rest = words::split(left).len();
            assert!(rest < words.len() - self.read, "{text}: an answer that takes no word goes to the AI");
            self.read = words.len() - rest;
            self.asks_ai = rest > 0 && !known.again && !(is_over && steps::goes_on(left, &KEPT));
        }
    }

    /// First the pause, and then the end as the ear has heard it once more.
    fn sentence(&mut self, pause: &str, end: &str, screen: &[&str]) {
        (self.read, self.asks_ai) = (0, false);
        self.hears(pause, false, screen);
        self.hears(end, true, screen);
    }
}

#[rustfmt::skip]
const TALKS: &[&str] = &[
    "tab Members, 48", "tab Numbers", "tab Calendar", "button Settings", "row Lena Moor, Seeds for spring, 9:12",
];

#[test]
fn another_word_at_the_end_is_not_lost_and_nothing_is_pressed_twice() {
    const MEMBERS: &str = "Members, 48";
    for (pause, end, did, asks_ai) in [
        ("Open the members", "Open the members.", &[MEMBERS][..], false),
        ("Open the members", "Open members, please.", &[MEMBERS], false),
        ("Open the members", "Okay, can you open the members.", &[MEMBERS], false),
        ("Okay, open the members", "Open the members.", &[MEMBERS], false),
        ("Go to the members", "Let's go to the members.", &[MEMBERS], false),
        ("Go to the members", "Go to the members section.", &[MEMBERS], false),
        ("Open the members", "Open the numbers.", &[MEMBERS, "Numbers"], false),
        (
            "Yo, I needed you to go to the members",
            "Yo, I needed you to go to the numbers.",
            &[MEMBERS, "Numbers"],
            false,
        ),
        ("Open the members", "Open the member.", &[MEMBERS], false),
        ("Open the members", "Open the embers.", &[MEMBERS], true),
        ("Open the members", "Open the members of the choir.", &[MEMBERS], true),
        ("Open the members", "Open the members and open the calendar.", &[MEMBERS, "Calendar"], false),
    ] {
        let mut eye = Eye::new("Garden club");
        eye.hears(pause, false, TALKS);
        assert_eq!(eye.did, [MEMBERS], "{pause}: in the pause");
        eye.hears(end, true, TALKS);
        let did: Vec<String> = did.iter().map(ToString::to_string).collect();
        assert_eq!((&eye.did, eye.asks_ai), (&did, asks_ai), "{pause} ... {end}");
    }
}

#[test]
fn another_word_in_a_second_pause_waits_for_the_end() {
    let mut eye = Eye::new("Garden club");
    for (text, is_over, did) in [
        ("Open the members", false, &["Members, 48"][..]),
        ("Open the numbers", false, &["Members, 48"]),
        ("Open the numbers.", true, &["Members, 48", "Numbers"]),
    ] {
        eye.hears(text, is_over, TALKS);
        assert!(eye.did == did && !eye.asks_ai, "{text}: {:?}", eye.did);
    }
}

#[test]
fn after_a_stop_the_name_alone_is_no_end_of_that_sentence() {
    let mut eye = Eye::new("Garden club");
    eye.hears("Open the members", false, TALKS);
    eye.orders.wrong(&Wrong { all: false });
    let Reading::Known(known) = eye.ask("the members.", true, TALKS) else { panic!("it is a name") };
    assert_eq!(known.done, "clicked “Members, 48”");
}

/// "Scroll down" is known to the eye and not to the engine, so it gets that back.
#[test]
fn what_follows_a_press_and_only_the_eye_knows_is_given_back_to_it() {
    let mut eye = Eye::new("Garden club");
    eye.hears("Open the members", false, TALKS);
    let text = "the members and scroll down";
    let Reading::Known(known) = eye.ask(text, false, TALKS) else { panic!("the eye has to look at the rest") };
    assert_eq!((&text[known.rest..], known.again, known.steps.len()), (" and scroll down", true, 1));
    assert_eq!((known.steps[0]["type"].as_str(), known.done.as_str()), (Some("wait"), "nothing more"));
}

#[test]
fn the_next_step_is_done_while_they_still_speak_and_the_press_not_once_more() {
    let mut eye = Eye::new("Garden club");
    eye.hears("Open the members", false, TALKS);
    let text = "the members and then go to the calendar and open the";
    let asked = Asked { text: text.into(), front: None, is_over: false, presses: true, flows: true };
    let world = Told { apps: &[], ..told("Program", false) };
    let Reading::Known(known) = eye.orders.reads(&asked, &world, &mut || Some(window("Garden club", TALKS))) else {
        panic!("the next step is clear")
    };
    assert_eq!((known.done.as_str(), text[known.rest..].trim()), ("clicked “Calendar”", "open the"));
}

/// They say it again because nothing has come of it, or the eye was told in a pause and they went on speaking.
#[test]
fn an_order_that_is_said_again_is_carried_out_again() {
    let mut eye = Eye::new("Garden club");
    eye.sentence("View the members", "View the members, please.", TALKS);
    eye.sentence("View the members", "View the members.", TALKS);
    assert_eq!(eye.did, ["Members, 48"; 2]);
    let eye = Eye::new("Garden club");
    assert!(matches!(eye.ask("View the members", false, TALKS), Reading::Known(_)));
    let Reading::Known(known) = eye.ask("View the members, please.", true, TALKS) else { panic!("it is an order") };
    assert_eq!(known.done, "clicked “Members, 48”");
    for text in ["Messages.", "My playlist"] {
        assert!(!matches!(eye.ask(text, true, TALKS), Reading::Known(_)), "{text} is no end of that name");
    }
}

/// What is not known in a pause is for the AI, whatever comes of it at the end.
#[test]
fn a_learnt_order_in_other_words_waits_for_the_end_and_is_done_then() {
    let record = Record::default();
    let routines = Routines::default();
    let world = Told { apps: &[], ..told("Notes", false) };
    let ask = |text: &str, is_over: bool| {
        understood(text, is_over, true, &world, &mut || Some(window("Notes", &["button Back"])), &routines, &KEPT)
    };
    assert!(matches!(ask("Go to the reef tracker.", false), Reading::Unknown(_)));
    record.begin(Some("Open the reef tracker.".into()), Some("Notes".into()));
    let what = Do::Open { which: Which::Page("https://reef.example/".into()), front: true };
    let step = Step { window: None, app: None, modifiers: Vec::new(), mode: Mode::Auto, what };
    let app = String::from("Helium");
    record.add(Seen { step, app, on: None, is_search: false, is_secret: false, is_quiet: true });
    assert!(routines.learn("Open the reef tracker.", "Done.", &record));
    assert!(matches!(ask("Go to the reef tracker.", false), Reading::More));
    let Reading::Known(known) = ask("Go to the reef tracker.", true) else { panic!("it is learnt") };
    assert_eq!((&known.steps[0]["url"], known.rest), (&json!("https://reef.example/"), 23));
    assert_eq!(known.done, "opened https://reef.example/");
}

/// CASES=file cargo test --release single_orders_as_the_eye_asks -- --ignored --nocapture : how many sentences of a file press the right
/// thing, asked in the first short pause and only then at the end. BEFORE="Yo, Eyeline, I needed to " stands before each, PAUSES=1 also
/// asks after every other word, HALF=a or b takes every other sentence, and OUT=file tells which.
#[test]
#[ignore = "needs a file with sentences"]
fn single_orders_as_the_eye_asks() {
    let var = |name: &str| std::env::var(name).ok();
    let all: Value = serde_json::from_slice(&std::fs::read(var("CASES").unwrap()).unwrap()).unwrap();
    let before = var("BEFORE").unwrap_or_default();
    // Right and wrong presses in the pause, those at the end, and what is for the AI. The same again for a pause in the middle.
    let (mut counts, mut told) = ([[0; 5]; 2], Vec::new());
    for (at, one) in all.as_array().unwrap().iter().enumerate() {
        if var("HALF").is_some_and(|half| (at % 2 == 0) != (half == "a")) {
            continue;
        }
        let word = |one: &Value, name: &str| one[name].as_str().unwrap().trim().to_string();
        let controls: Vec<String> = one["controls"]
            .as_array()
            .unwrap()
            .iter()
            .map(|one| word(one, "role") + " " + &word(one, "label"))
            .collect();
        let controls: Vec<&str> = controls.iter().map(String::as_str).collect();
        let text = word(one, "text");
        let text = if before.is_empty() { text } else { format!("{before}{}{}", text[..1].to_lowercase(), &text[1..]) };
        let ends = text.char_indices().filter(|one| one.1 == ' ').map(|one| one.0).filter(|_| var("PAUSES").is_some());
        for end in ends.chain([text.len()]) {
            let mut eye = Eye::new(&word(one, "app"));
            eye.hears(&text[..end], false, &controls);
            let is_early = !eye.did.is_empty();
            // A pause in the middle that did nothing changes nothing.
            if end < text.len() && !is_early {
                continue;
            }
            eye.hears(&text, true, &controls);
            let (did, asks_ai) = (eye.did, eye.asks_ai);
            let is_right = did.len() == 1 && did[0] == word(one, "want") && !asks_ai;
            let kind = if did.is_empty() { 4 } else { 2 * usize::from(!is_early) + usize::from(!is_right) };
            counts[usize::from(end < text.len())][kind] += 1;
            told.push(json!({"case": at, "text": text, "pause": text[..end], "want": one["want"], "early": is_early, "did": did, "ai": asks_ai}));
        }
    }
    for (name, [right, other, right_later, other_later, none]) in
        ["whole", "with a pause in the middle"].iter().zip(counts)
    {
        println!(
            "{name}: {right} right in the pause, {other} other; {right_later} right at the end, {other_later} other; {none} for the AI"
        );
    }
    if let Some(file) = var("OUT") {
        std::fs::write(file, json!(told).to_string()).unwrap();
    }
}

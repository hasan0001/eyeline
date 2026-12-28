//! Whole orders on a small computer whose screens change, carried out as the eye does it: a step, a new look, the next step.

use super::super::small::Kept;
use super::super::{steps, understood};
use super::press::page;
use super::*;
use crate::quiet::elements::Listed;

/// What can be used in each app, and what each press shows then.
#[rustfmt::skip]
const SCREENS: &[(&str, &[&str])] = &[
    ("Slack", &["row general", "row design", "row random", "row Kim Lee", "row Omar Diaz", "button New message", "field Search", "button Huddle"]),
    ("design", &["row general", "row design", "row Kim Lee", "tab Messages", "tab Files", "tab Pins", "field Message to design", "button Send now"]),
    ("Kim Lee", &["row general", "row design", "row Kim Lee", "tab Messages", "tab Files", "field Message to Kim Lee", "button Send now"]),
    ("Files", &["link logo-final.png", "link brand colours.pdf", "button Sort by date", "field Search files"]),
    ("Spotify", &["button Home", "button Your Library", "field What do you want to play?", "button Play", "button Shuffle", "row Morning Coffee, playlist", "row Rainy Day Jazz, playlist"]),
    ("Morning Coffee, playlist", &["button Play Morning Coffee", "button Shuffle", "button Download", "row First Light, Ana Sol", "row Slow River, The Porters"]),
    ("System Settings", &["row Wi-Fi", "row Bluetooth", "row Displays", "row Sound", "row Appearance", "field Search"]),
    ("Appearance", &["button Back", "radio Light", "radio Dark", "radio Auto", "menu Accent colour"]),
    ("Notes", &["button New Note", "field Search", "row Shopping, yesterday", "row Ideas for the garden", "button Delete"]),
];

struct Computer {
    app: &'static str,
    screen: &'static str,
    did: Vec<String>,
}

impl Computer {
    fn window(&self) -> Window {
        let mut elements = SCREENS.iter().find(|one| one.0 == self.screen).map_or(Vec::new(), |one| page(one.1));
        elements.iter_mut().zip(1..).for_each(|(one, id)| one.id = id);
        let frame = crate::quiet::Rect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 };
        Window { app: self.app.into(), number: 1, title: self.screen.into(), frame, elements, is_partial: false }
    }

    fn does(&mut self, step: &Value) {
        let word = |name: &str| step[name].as_str().unwrap_or_default().to_string();
        let label = |id: &Value| self.window().elements[id.as_u64().unwrap() as usize - 1].label.clone();
        let named = |name: &str| SCREENS.iter().map(|one| one.0).find(|screen| screen.eq_ignore_ascii_case(name));
        match word("type").as_str() {
            "open_app" | "open" => {
                if let Some(app) = named(&word("app")) {
                    (self.app, self.screen) = (app, app);
                }
                self.did.push(format!("open {}", named(&word("app")).unwrap_or(&word("url"))));
            }
            "click" => {
                let label = label(&step["element"]);
                self.screen = named(&label).unwrap_or(self.screen);
                self.did.push(format!("press {label}"));
            }
            "type" => self.did.push(format!("type {} in {}", word("text"), label(&step["element"]))),
            "wait" => {}
            _ => self.did.push(format!("{} {}", word("type"), word("key"))),
        }
    }
}

const APPS: &[&str] = &["Helium", "Finder", "Notes", "Slack", "Spotify", "System Settings", "Mail"];

/// What is done without an AI, and the words that it gets.
fn done(front: &'static str, text: &str) -> (Vec<String>, String) {
    let small = Kept::default();
    let mut computer = Computer { app: front, screen: front, did: Vec::new() };
    let mut left = text.to_string();
    for _ in 0..8 {
        let world = Told { apps: APPS, ..told(computer.app, false) };
        let mut look = || Some(computer.window());
        let Reading::Known(known) = understood(&left, true, true, &world, &mut look, &Routines::default(), &small)
        else {
            break;
        };
        known.steps.iter().for_each(|step| computer.does(step));
        left = left[known.rest..].to_string();
        if left.is_empty() || !steps::goes_on(&left, &small) {
            break;
        }
    }
    (computer.did, left)
}

#[test]
fn a_whole_order_needs_no_ai() {
    let mut wrong = Vec::new();
    for (front, text, did) in [
        ("Notes", "Open Slack and click on design.", &["open Slack", "press design"][..]),
        (
            "Notes",
            "okay so can you open slack and then go to the design channel please",
            &["open Slack", "press design"],
        ),
        ("Slack", "Open the chat with Kim, then go to files.", &["press Kim Lee", "press Files"]),
        (
            "Notes",
            "open spotify and play the morning coffee playlist",
            &["open Spotify", "press Morning Coffee, playlist"],
        ),
        ("Slack", "Search for budget 2026.", &["type budget 2026 in Search", "key enter"]),
        (
            "Notes",
            "I need you to open the system settings, go to appearance and choose dark",
            &["open System Settings", "press Appearance", "press Dark"],
        ),
        (
            "Kim Lee",
            "write the meeting starts at ten in the message field",
            &["type the meeting starts at ten in Message to Kim Lee"],
        ),
        (
            "Notes",
            "alright I need you to open Slack, go to Kim and write I am five minutes late",
            &["open Slack", "press Kim Lee", "type I am five minutes late in Message to Kim Lee"],
        ),
        ("Spotify", "go to my library, no wait, go home", &["press Home"]),
        ("Mail", "Open Slack, no wait, open notes.", &["open Notes"]),
        (
            "Notes",
            "Open the system settings, sorry, I mean open Slack and go to the design channel.",
            &["open Slack", "press design"],
        ),
        ("Notes", "open Slack and go to random, no, go to design", &["open Slack", "press design"]),
        (
            "design",
            "go to files and sort them by date and open the logo",
            &["press Files", "press Sort by date", "press logo-final.png"],
        ),
    ] {
        let done = done(front, text);
        if done != (did.iter().map(ToString::to_string).collect(), String::new()) {
            wrong.push(format!("{text}: {done:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn what_takes_thought_and_what_sends_is_left_to_the_ai() {
    let (did, left) = done("Notes", "Open Slack and tell me what Kim wants from me.");
    assert_eq!((did, left.as_str()), (vec!["open Slack".to_string()], "tell me what Kim wants from me."));
    // The only field is there for searches, so nobody knows where the words belong.
    let (did, left) = done("Notes", "make a new note and type milk, eggs and bread");
    assert_eq!((did.len(), left.as_str()), (1, "type milk, eggs and bread"));
    for (front, text) in [
        ("Kim Lee", "What does Kim want from me?"),
        ("Kim Lee", "Tell her that I will be late."),
        ("Kim Lee", "Send her see you at ten."),
        ("Notes", "Delete the shopping note and empty the trash."),
        ("Slack", "Play the game and win it as fast as you can."),
        ("Notes", "Call it Book club and set the place to the old library."),
        ("Kim Lee", "put tobias reiner in the to and lunch on friday in the subject"),
    ] {
        assert_eq!(done(front, text), (Vec::new(), text.into()), "{text}");
    }
}

/// The eye asks in the first short pause, and what it hears then is final.
fn in_a_pause(front: &'static str, text: &str) -> Reading {
    let computer = Computer { app: front, screen: front, did: Vec::new() };
    let world = Told { apps: APPS, ..told_at(front) };
    understood(text, false, true, &world, &mut || Some(computer.window()), &Routines::default(), &Kept::default())
}

#[test]
fn a_whole_order_is_not_given_up_in_a_pause() {
    for text in
        ["Go to the design channel and open the files tab.", "I need you to open the chat with Kim, then go to files."]
    {
        assert!(matches!(in_a_pause("Slack", text), Reading::More), "{text}");
    }
    // What the engine would leave to the AI at the end too, that may begin at once.
    for text in [
        "Play the game and win it as fast as you can.",
        "What does Kim want from me and when?",
        "Delete the shopping note and empty the trash.",
        "Okay, delete the shopping note. There are two of them, I need you to delete both.",
        "just give me the main thing",
    ] {
        assert!(matches!(in_a_pause("Slack", text), Reading::Unknown(_)), "{text}");
    }
}

#[test]
fn how_somebody_begins_an_order_is_not_part_of_it() {
    for before in ["Yo, Eyeline, I needed to ", "Yo, I needed you to ", "Eyeline, "] {
        let text = format!("{before}open the chat with Kim.");
        assert!(matches!(in_a_pause("Slack", &text), Reading::More), "{text}");
        assert_eq!(done("Slack", &text), (vec!["press Kim Lee".into()], String::new()), "{text}");
    }
}

#[test]
fn a_page_on_their_browser_needs_no_ai() {
    let (did, left) = done("Notes", "I need to open GitHub on my browser.");
    assert_eq!((did, left.as_str()), (vec!["open https://github.com/".into()], ""));
}

#[test]
fn what_prints_or_records_is_left_to_the_ai() {
    let window = |all: &[&str]| {
        let mut elements = page(all);
        elements.iter_mut().zip(1..).for_each(|(one, id)| one.id = id);
        let frame = crate::quiet::Rect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 };
        Window { app: "Notes".into(), number: 1, title: "Notes".into(), frame, elements, is_partial: false }
    };
    let (world, small) = (Told { apps: APPS, ..told_at("Notes") }, Kept::default());
    for text in ["print it and then put it in the archive", "record the meeting and go to files"] {
        let mut look = || Some(window(&["button Print all", "button Record", "button Archive", "tab Files"]));
        let reading = understood(text, true, true, &world, &mut look, &Routines::default(), &small);
        assert!(!matches!(reading, Reading::Known(_)), "{text}");
    }
}

/// Word by word, as they are heard: what is done before the sentence is over, and after which word.
fn while_speaking(front: &'static str, text: &str) -> Vec<(String, String)> {
    let small = Kept::default();
    let mut computer = Computer { app: front, screen: front, did: Vec::new() };
    let (mut from, mut told) = (0, Vec::new());
    let ends = text.char_indices().filter(|one| one.1 == ' ').map(|one| one.0);
    for end in ends {
        let world = Told { apps: APPS, ..told_at(computer.app) };
        let Some(known) = steps::clear(&text[from..end], &world, &mut || Some(computer.window()), &small) else {
            continue;
        };
        known.steps.iter().for_each(|step| computer.does(step));
        from += known.rest;
        told.push((computer.did.last().cloned().unwrap(), text[..end].rsplit(' ').next().unwrap().to_string()));
    }
    told
}

fn told_at(app: &str) -> Told {
    told(app, false)
}

#[test]
fn a_step_is_clear_as_soon_as_the_next_one_begins() {
    let done = |front, text| {
        let told = while_speaking(front, text);
        told.into_iter().map(|(did, word)| format!("{did} at {word}")).collect::<Vec<_>>()
    };
    let text = "okay open Slack and go to the design channel and then open the files tab please";
    assert_eq!(done("Notes", text), ["open Slack at to", "press design at the"]);
    // One step, a question, what is typed, and what is taken back wait for the end.
    for text in [
        "go to random no wait go to design please now",
        "go to random sorry I mean go to design please now",
        "open the chat with Kim and Omar from yesterday",
        "what does Kim want from me and when",
        "write milk and eggs and bread in the search field",
        "delete the shopping note and open the trash",
    ] {
        assert_eq!(done("Slack", text), [""; 0], "{text}");
    }
}

/// HEARD=file cargo test --release while_somebody_speaks -- --ignored --nocapture : when each step is clear, for words with their time as
/// `--check-hearing anybody words FILE` of the Mac eye prints them. FRONT names the app in front.
#[test]
#[ignore = "needs words with their time"]
fn while_somebody_speaks() {
    let file = std::fs::read_to_string(std::env::var("HEARD").unwrap()).unwrap();
    let front: &'static str = String::leak(std::env::var("FRONT").unwrap_or("Notes".into()));
    let small = Kept::default();
    let (mut computer, mut before, mut from) =
        (Computer { app: front, screen: front, did: Vec::new() }, Vec::<String>::new(), 0);
    for line in file.lines().filter_map(|line| line.strip_prefix("WORDS\t")) {
        let (time, text) = line.split_once('\t').unwrap();
        let words: Vec<String> = text.split_whitespace().map(Into::into).collect();
        let plain = |word: &String| words::plain(&word.to_lowercase().replace("okay", "ok"));
        let steady = words.iter().zip(&before).take_while(|(one, other)| plain(one) == plain(other)).count();
        println!("{time:>6} ms  {}", words[..steady].join(" ") + " ... " + &words[steady..].join(" "));
        let left = words[from.min(steady)..steady].join(" ");
        let world = Told { apps: APPS, ..told_at(computer.app) };
        if let Some(known) = steps::clear(&left, &world, &mut || Some(computer.window()), &small) {
            known.steps.iter().for_each(|step| computer.does(step));
            from += left[..known.rest].split_whitespace().count();
            println!("{time:>6} ms  ======> {}", computer.did.last().unwrap());
        }
        before = words;
    }
}

/// cargo test --release how_long -- --ignored --nocapture : what one sentence and a full screen take in time and memory.
#[test]
#[ignore = "measures, and is no test"]
fn how_long_it_takes() {
    let small = Kept::default();
    let text =
        "okay so can you open slack and then go to the design channel and write see you at ten in the message field";
    small.steps(text).unwrap();
    let began = std::time::Instant::now();
    (0..50).for_each(|_| drop(small.steps(text)));
    println!("cut into steps: {:.1} ms", began.elapsed().as_secs_f64() * 20.0);
    let labels: Vec<String> =
        (0..160).map(|at| format!("link Report {at} about the garden, the house and the street")).collect();
    let elements = page(&labels.iter().map(String::as_str).collect::<Vec<_>>());
    let frame = crate::quiet::Rect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 };
    let window = Window { app: "Mail".into(), number: 1, title: "Mail".into(), frame, elements, is_partial: false };
    let began = std::time::Instant::now();
    (0..5).for_each(|_| drop(small.guess("open the one about the street", &window)));
    println!("160 controls: {:.0} ms", began.elapsed().as_secs_f64() * 200.0);
}

/// WORLD=file cargo test --release a_made_up_computer -- --ignored --nocapture : how many whole orders are carried out rightly on the
/// screens of a file. EYE=1: asked as the eye asks, in the first short pause and only then at the end. OLD=1: as it was before orders
/// were cut into steps. TELL=1 shows them. HALF=a or b: every other one.
#[test]
#[ignore = "needs a file with screens and orders"]
fn a_made_up_computer() {
    let file = std::fs::read_to_string(std::env::var("WORLD").unwrap()).unwrap();
    let [is_old, tells, is_eye] = ["OLD", "TELL", "EYE"].map(|name| std::env::var(name).is_ok());
    let (mut screens, mut orders) = (Vec::<(String, String, Vec<(Listed, Option<String>)>)>::new(), Vec::new());
    let mut front = String::new();
    for line in file.lines().map(str::trim).filter(|line| !line.is_empty()) {
        match line.split_at(2) {
            ("# ", rest) => {
                let (name, app) = rest.split_once('|').unwrap();
                let (name, app) = (name.trim().to_string(), app.trim());
                screens.push((name.clone(), if app == "app" { name } else { app.into() }, Vec::new()));
            }
            ("@ ", rest) => front = rest.trim().into(),
            ("> ", rest) => orders.push((front.clone(), rest.to_string(), Vec::<String>::new())),
            ("= ", rest) => orders.last_mut().unwrap().2.push(rest.trim().into()),
            _ => {
                let (control, shows) = line.split_once("=>").map_or((line, None), |(a, b)| (a.trim(), Some(b.trim())));
                let mut one = page(&[control]).remove(0);
                let (.., all) = screens.last_mut().unwrap();
                one.id = all.len() as u64 + 1;
                all.push((one, shows.map(Into::into)));
            }
        }
    }
    // HALF=a may be read by whoever builds it, and HALF=b is only counted.
    if let Ok(half) = std::env::var("HALF") {
        let mut at = 0;
        orders.retain(|_| (at % 2 == 0, at += 1).0 == (half == "a"));
    }
    let apps: Vec<&'static str> =
        screens.iter().filter(|one| one.0 == one.1).map(|one| &*String::leak(one.0.clone())).collect();
    let (small, apps) = (Kept::default(), &*Vec::leak(apps));
    // Whole and right, right as far as it went and the rest for the AI, wrong, and none of it.
    let (mut whole, mut begun, mut wrong, mut none, mut slowest, mut early) = (0, 0, 0, 0, 0, 0);
    for (front, text, wanted) in &orders {
        let (mut screen, mut did, mut left) = (front.clone(), Vec::new(), text.clone());
        let began = std::time::Instant::now();
        for _ in 0..8 {
            let (_, app, all) = screens.iter().find(|one| one.0 == screen).unwrap_or_else(|| panic!("no {screen}"));
            let world = Told { apps, ..told(app, false) };
            let mut look = || {
                let elements: Vec<Listed> = all.iter().map(|one| one.0.clone()).collect();
                let frame = crate::quiet::Rect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 };
                Some(Window {
                    app: app.to_string(),
                    number: 1,
                    title: screen.clone(),
                    frame,
                    elements,
                    is_partial: false,
                })
            };
            let nothing = Routines::default();
            let in_pause = (is_eye && did.is_empty() && left == *text)
                .then(|| understood(&left, false, true, &world, &mut look, &nothing, &small));
            early += i32::from(matches!(in_pause, Some(Reading::Known(_))));
            let reading = match is_old {
                // What is not known in a pause is for the AI.
                false if matches!(in_pause, Some(Reading::Known(_) | Reading::Unknown(_))) => in_pause.unwrap(),
                false => understood(&left, true, true, &world, &mut look, &nothing, &small),
                true => match super::super::read(&left, true, &world, &nothing) {
                    Reading::Unknown(_) => super::super::press(&left, true, look, &small).unwrap_or(Reading::More),
                    reading => reading,
                },
            };
            let Reading::Known(known) = reading else { break };
            let mut next = screen.clone();
            for step in &known.steps {
                let word = |name: &str| step[name].as_str().unwrap_or_default().to_string();
                let used = step["element"].as_u64().map(|id| &all[id as usize - 1]);
                match word("type").as_str() {
                    "wait" => {}
                    "open_app" | "open" => {
                        let app = apps.iter().find(|app| app.eq_ignore_ascii_case(&word("app")));
                        next = app.map_or(next, ToString::to_string);
                        did.push(format!("open {}", app.map_or(word("url"), ToString::to_string)));
                    }
                    "click" => {
                        let (one, shows) = used.unwrap();
                        next = shows.clone().unwrap_or(next);
                        did.push(format!("press {}", one.label));
                    }
                    "type" => did.push(format!("type {} in {}", word("text"), used.map_or("", |one| &one.0.label))),
                    kind if word("key") != "enter" => did.push(format!("{kind} {}", word("key"))),
                    _ => {}
                }
            }
            screen = next;
            left = left[known.rest..].to_string();
            if left.is_empty() || is_old || !steps::goes_on(&left, &small) {
                break;
            }
        }
        slowest = slowest.max(began.elapsed().as_millis());
        let is_all = wanted.last().is_none_or(|last| last != "AI");
        let wanted: Vec<String> = wanted.iter().filter(|step| *step != "AI").map(|step| step.to_lowercase()).collect();
        let done: Vec<String> = did.iter().map(|step| step.to_lowercase()).collect();
        let is_right = wanted.starts_with(&done);
        let kind = match (is_right, done.len() == wanted.len() && left.is_empty() == is_all, done.is_empty()) {
            (true, true, _) => (&mut whole, "whole"),
            (false, ..) => (&mut wrong, "WRONG"),
            (.., true) => (&mut none, "none"),
            _ => (&mut begun, "begun"),
        };
        *kind.0 += 1;
        if tells {
            println!("{:5} [{front}] {text}\n      did {did:?} left {left:?}\n      not {wanted:?}", kind.1);
        }
    }
    println!(
        "{} orders: {whole} as they should be ({early} begun in the pause), {begun} begun and then given to the AI, {none} given to it whole, {wrong} with a wrong step; \
         the longest took {slowest} ms",
        orders.len()
    );
}

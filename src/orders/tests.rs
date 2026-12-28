//! What is understood without an AI, and what must not be.

use super::*;

mod early;
mod everyday;
mod press;
mod steps;

fn read(text: &str, is_over: bool, world: &Told) -> Reading {
    super::read(text, is_over, world, &Routines::default())
}

/// A desktop with some apps on it and one in front.
struct Told {
    front: Option<Front>,
    apps: &'static [&'static str],
}

impl World for Told {
    fn front(&self) -> Option<&Front> {
        self.front.as_ref()
    }

    fn is_app(&self, name: &str) -> bool {
        self.apps.iter().any(|app| app.eq_ignore_ascii_case(name))
    }

    fn is_running(&self, name: &str) -> bool {
        self.is_app(name)
    }

    fn files(&self, name: &str) -> Found {
        files::find(name, PATIENCE)
    }

    fn is_folder(&self, path: &Path) -> bool {
        path.extension().is_none()
    }

    fn home(&self) -> Option<PathBuf> {
        Some("/Users/ann".into())
    }
}

const APPS: &[&str] =
    &["Helium", "Safari", "Finder", "Notes", "Mail", "Spotify", "Microsoft Excel", "Adobe Photoshop", "Calendar"];
const KEY: &str = if cfg!(target_os = "macos") { "meta" } else { "ctrl" };

fn told(front: &str, is_new_tab: bool) -> Told {
    let front = Front { name: front.into(), is_browser: builtin::is_browser(front), is_new_tab };
    Told { front: Some(front), apps: APPS }
}

pub fn nowhere() -> impl World {
    Told { front: None, apps: &[] }
}

fn read_in(front: &str, text: &str) -> Reading {
    super::read(text, true, &told(front, false), &Routines::default())
}

fn known(world: &Told, text: &str) -> Known {
    match read(text, true, world) {
        Reading::Known(known) => known,
        Reading::Unknown(hint) => panic!("{text:?} is not known: {hint:?}"),
        Reading::More => panic!("{text:?} waits for more"),
    }
}

/// The steps for this and the words that are left, with Notes in front.
fn steps(text: &str) -> (Value, String) {
    let known = known(&told("Notes", false), text);
    (json!(known.steps), text[known.rest..].to_string())
}

fn page(url: &str) -> Value {
    json!([{"type": "open", "url": url, "front": true}])
}

fn is_page(text: &str, url: &str) {
    assert_eq!(steps(text), (page(url), String::new()), "{text}");
}

#[test]
fn pages_are_opened_by_the_names_and_addresses_that_people_say() {
    for text in [
        "open YouTube",
        "Hey, can you open YouTube, please?",
        "Go to youtube.",
        "Eyeline, open up YouTube for me, thanks.",
    ] {
        is_page(text, "https://www.youtube.com/");
    }
    is_page("open YouTube Studio", "https://studio.youtube.com/");
    is_page("take me to the GitHub website", "https://github.com/");
    is_page("open example.com", "https://example.com");
    is_page("Go to https://Example.com/Some/Path?x=1.", "https://example.com/Some/Path?x=1");
    is_page("go to example dot com", "https://example.com");
    is_page("open github dot com slash foo", "https://github.com/foo");
    is_page("visit claude.ai", "https://claude.ai");
    is_page("Open GitHub on my browser.", "https://github.com/");
    // Behind the name it says where.
    let (done, _) = steps("open YouTube in Safari");
    assert_eq!(done, json!([{"type": "open", "url": "https://www.youtube.com/", "front": true, "app": "Safari"}]));
    // The browser in front is the one that is meant.
    let done = known(&told("Helium", false), "open Gmail");
    assert_eq!(done.steps[0]["app"], "Helium");
    // In an empty new tab the page opens there, and not in one more.
    let done = known(&told("Helium", true), "go to example.com/a");
    assert_eq!(json!(done.steps), json!([{"type": "type", "text": "example.com/a\n", "app": "Helium"}]));
}

#[test]
fn the_web_and_the_sites_are_searched_for_what_was_said() {
    let web = |words: &str| format!("https://www.google.com/search?q={words}");
    is_page("search the web for Rust & C++ news", &web("Rust%20%26%20C%2B%2B%20news"));
    is_page("Google how tall is the Eiffel Tower?", &web("how%20tall%20is%20the%20Eiffel%20Tower"));
    is_page("please google cats and dogs", &web("cats%20and%20dogs"));
    is_page("look up flights to Rome online", &web("flights%20to%20Rome"));
    is_page("search for flights to Rome on the web, please", &web("flights%20to%20Rome"));
    is_page("search the web for how to cook rice", &web("how%20to%20cook%20rice"));
    is_page("look up how to renew a passport online", &web("how%20to%20renew%20a%20passport%20online"));
    is_page("search the web for restaurants near me", &web("restaurants%20near%20me"));
    is_page("search YouTube for lo-fi beats", "https://www.youtube.com/results?search_query=lo-fi%20beats");
    is_page("Search for lo-fi beats on YouTube.", "https://www.youtube.com/results?search_query=lo-fi%20beats");
    is_page("on YouTube, search for lo-fi beats", "https://www.youtube.com/results?search_query=lo-fi%20beats");
    is_page("open YouTube and search for lo-fi beats", "https://www.youtube.com/results?search_query=lo-fi%20beats");
    is_page("search google maps for Oslo airport", "https://www.google.com/maps/search/?api=1&query=Oslo%20airport");
    is_page("search Gmail for invoice", "https://mail.google.com/mail/#search/invoice");
    is_page("search YouTube for Apocalypse Now", "https://www.youtube.com/results?search_query=Apocalypse%20Now");
}

#[test]
fn search_for_needs_a_place_to_search_in() {
    assert!(matches!(read_in("Notes", "search for cats"), Reading::Unknown(None)));
    assert!(matches!(read_in("Helium", "search for cats"), Reading::Unknown(None)), "the page can have a search");
    let done = known(&told("Helium", true), "and search for cats");
    assert_eq!(json!(done.steps), json!([{"type": "type", "text": "cats\n", "app": "Helium"}]));
    // What looks like an address would be opened as one.
    let done = known(&told("Helium", true), "search for node.js");
    assert_eq!(done.steps[0]["text"], "https://www.google.com/search?q=node.js\n");
    let done = known(&told("Notes", false), "in Helium, search for cats");
    assert_eq!((done.steps.len(), &done.steps[0]["app"]), (1, &json!("Helium")));
}

#[test]
fn several_orders_are_done_one_after_the_other_and_the_ai_gets_the_rest() {
    let text = "In Helium, open a new tab, search for hedgehogs, and open the first result.";
    let (done, rest) = steps(text);
    let search =
        json!({"type": "open", "url": "https://www.google.com/search?q=hedgehogs", "front": true, "app": "Helium"});
    // The page has a tab of its own, so there is no empty one beside it.
    assert_eq!(done, json!([search, {"type": "wait", "ms": READY}]));
    assert_eq!(rest, "open the first result.");
    let (done, rest) = steps("Open the folder Garden Plans and tell me what is in it");
    assert_eq!(
        (done[0]["path"].as_str(), rest.as_str()),
        (Some("/Volumes/Big/Video/Garden Plans"), "tell me what is in it")
    );
    let (done, rest) = steps("Open YouTube. What is the weather like?");
    assert_eq!(
        (done[0]["url"].as_str(), rest.as_str()),
        (Some("https://www.youtube.com/"), "What is the weather like?")
    );
    // Two pages are two pages, and a folder does not open in a browser.
    let (done, _) = steps("open YouTube and open Gmail");
    assert_eq!(
        (done[0]["url"].as_str(), done[2]["url"].as_str()),
        (Some("https://www.youtube.com/"), Some("https://mail.google.com/"))
    );
    assert!(matches!(read_in("Notes", "in Helium, open the folder Garden Plans"), Reading::Unknown(None)));
    assert!(matches!(read_in("Notes", "on YouTube, open Gmail"), Reading::Unknown(None)));
    let known = known(&told("Helium", false), "open a new tab then open YouTube and open a new window");
    assert_eq!(known.done, "opened YouTube in a new tab and opened a new window");
}

#[test]
fn a_file_or_folder_is_opened_if_exactly_one_is_called_so() {
    let path = |text: &str| steps(text).0[0]["path"].as_str().map(str::to_string);
    let shorts = Some("/Volumes/Big/Video/Garden Plans".to_string());
    for text in [
        "open the folder Garden Plans",
        "open the Garden Plans folder please",
        "Open Garden Plans.",
        "pull up the garden plans",
        "show me the folder called garden plans",
        "go to the garden plans folder",
    ] {
        assert_eq!(path(text), shorts, "{text}");
    }
    assert_eq!(path("open the file invoice march").as_deref(), Some("/Users/ann/Documents/Invoice March.pdf"));
    let (done, _) = steps("open invoice march in Microsoft Excel");
    assert_eq!(done[0]["app"], "Microsoft Excel");
    // Two are called so, and one only has it in its name: the AI gets to know them.
    for (text, path) in
        [("open the Budget file", "/Users/ann/Old/Budget.xlsx"), ("open the draft document", "Garden Plans Draft.md")]
    {
        let Reading::Unknown(Some(hint)) = read_in("Notes", text) else { panic!("{text}") };
        assert!(hint.starts_with('(') && hint.ends_with(')') && hint.contains(path) && hint.len() <= 500, "{hint}");
    }
}

#[test]
fn a_shortcut_is_pressed_only_where_it_is_known_to_mean_that() {
    let key = |front: &str, text: &str| match read_in(front, text) {
        Reading::Known(known) => {
            Some(format!("{} in {}", known.steps[0]["key"].as_str().unwrap(), known.steps[0]["app"].as_str().unwrap()))
        }
        _ => None,
    };
    assert_eq!(key("Helium", "open a new window").as_deref(), Some("n in Helium"));
    assert_eq!(key("Finder", "new window").as_deref(), Some("n in Finder"));
    assert_eq!(key("Helium", "reload the page").as_deref(), Some("r in Helium"));
    assert_eq!(key("Adobe Photoshop", "save").as_deref(), Some("s in Adobe Photoshop"));
    // It would write a mail, set curves, close only a tab, save the page as a file.
    for (front, text) in [
        ("Mail", "new window"),
        ("Adobe Photoshop", "minimise the window"),
        ("Helium", "close this window"),
        ("Helium", "save"),
        ("Helium", "full screen"),
        ("Notes", "reload"),
    ] {
        assert_eq!(key(front, text), None, "{text} in {front}");
    }
    if cfg!(target_os = "macos") {
        assert_eq!(key("Notes", "close this window").as_deref(), Some("w in Notes"));
        assert_eq!(key("Helium", "minimize").as_deref(), Some("m in Helium"));
    }
    let find = known(&told("Helium", false), "find the words Refund policy on this page");
    assert_eq!(find.steps[0], json!({"type": "key", "key": "f", "modifiers": [KEY], "app": "Helium"}));
    assert_eq!(find.steps[2]["text"], "Refund policy");
    assert!(matches!(read_in("Notes", "find refund on this page"), Reading::Unknown(None)));
}

#[test]
fn a_name_may_go_on_until_the_sentence_is_over() {
    let early = |text: &str| match read(text, false, &told("Helium", false)) {
        Reading::Known(known) => format!("{} | {}", known.done, &text[known.rest..]),
        Reading::More => "more".into(),
        Reading::Unknown(_) => "no".into(),
    };
    for text in [
        "search the web",
        "search the web for",
        "search the web for cats",
        "open YouTube",
        "google",
        "google cats",
        "in Helium",
        "open the folder",
        "open the folder garden",
        "go to example.com",
        "open a",
        "open a new",
        "search for cats",
        "open a new window and",
    ] {
        assert_eq!(early(text), "more", "{text}");
    }
    assert_eq!(early("open a new window"), "opened a new window | ");
    assert_eq!(
        early("search the web for cats and tell me the best"),
        "searched the web for \"cats\" | tell me the best"
    );
    // The AI may begin early with these.
    for text in
        ["what is the weather", "open the second mail", "write a mail to Tom", "search for it", "google is down"]
    {
        assert_eq!(early(text), "no", "{text}");
    }
}

/// They sound like orders and mean something else, or something that has to be thought about.
#[rustfmt::skip]
const NOT_THESE: &[&str] = &[
    "open the second mail", "search for it", "go to sleep", "open the door", "find out what this costs", "open issues are what I want to see",
    "google is down", "show me how to do that", "open it", "open that", "open this folder", "open the last file", "open the new folder",
    "open the first video", "open a file", "open the file menu", "open the settings", "go to the settings", "go to work", "go to bed",
    "open the other document", "google it", "google that", "google this error", "google him", "google what that means", "google crashed",
    "google wants me to sign in", "google bought YouTube", "google maps is great", "google drive is full", "google docs", "google chrome is slow",
    "Google removed my video", "google and Apple are fighting", "google, open the door", "google my name", "google me", "google the same again",
    "search the web for this", "search the web for something nice", "search the web for my order", "search the web", "search for the button",
    "search YouTube for the next one", "search the web for how to open and close a file", "search the web for copy and paste",
    "google how to cut and paste", "search the web for cats, no, dogs", "open YouTube, no wait, Netflix", "open YouTube or Netflix",
    "open YouTube when I say go", "don't open YouTube", "do not open a new tab", "I opened a new tab", "if I open a new tab it crashes",
    "how do I open a new tab", "why does YouTube open", "did you open YouTube?", "open YouTube?", "open a new tab with my notes",
    "open the folder Garden Plans, the one on my desktop", "open the YouTube video", "open Facebook messages", "post it on YouTube",
    "I saw it on YouTube", "cats on YouTube", "find a good restaurant", "find my keys", "find me a flight to Rome", "find the comments on YouTube",
    "show me the comments on YouTube", "open Spotify", "open Slack or something", "open Bob@example.com", "open report.pdf and logo.ai",
    "open index.js", "open paint", "open garden plans and garden plans draft", "open the trip", "show me trip to rome",
    "go to messages", "open X", "open the picture of my dog", "open the video in full screen", "open the project settings",
    "save me a seat", "save it", "save this", "save what we did", "save the way we work", "save this as weekly report",
    "save this job", "print money", "reload the gun", "new window seat", "close the window behind me", "minimise the risk",
    "search my mails for the invoice", "search Gmail for the mail that Tom sent in March", "search the desktop for invoices",
    "look up", "look up Tom", "look up from your phone", "stop searching the web for cats", "never open YouTube", "open up about your feelings",
    "go on", "go on YouTube has it", "in Helium", "in Rome, open the door", "on YouTube they say it works", "tell me about YouTube",
    "open the YouTube tab", "switch to YouTube", "is YouTube open", "close the window", "close the window, it is cold", "minimise everything", "refresh my memory", "go to Amazon in Brazil",
    "open YouTube for a second and close it again", "google translate this", "look up how to get views on YouTube", "search the web for it and tell me",
    "open two new windows", "print this page twice", "save this file as a PDF", "open garden plans tomorrow", "find that on this page",
    "open YouTube. It is my favourite", "open the budget", "launch the attack", "visit my mother", "take me to the airport", "go to the store",
    "show me the money", "search party", "search me", "pull up a chair", "bring up the topic", "open wide", "open source is great", "YouTube", "", "please", "okay",
];

#[test]
fn what_only_sounds_like_an_order_does_nothing() {
    assert!(NOT_THESE.len() >= 60);
    for front in ["Helium", "Notes", "Finder", "Mail"] {
        for text in NOT_THESE {
            // A question mark ends it already.
            let more = if text.ends_with('?') { "" } else { "." };
            let polite = if more.is_empty() { text.to_string() } else { format!("Okay, {text}, please.") };
            for text in [text.to_string(), format!("{text}{more}"), polite] {
                if let Reading::Known(known) = read_in(front, &text) {
                    panic!("{text:?} in {front} did this: {}", json!(known.steps));
                }
            }
        }
    }
}

#[test]
fn over_http_the_eye_gets_steps_that_act_takes() {
    use crate::input::driver::{DESKTOP, desktop};
    use crate::input::tests::{TOKEN, acts, asked, served};
    let _turn = desktop(&[("Browser", 0..2020), ("Finder", 0..2020)]);
    let (app, addr) = served("orders");
    let order = |text: &str, is_over: bool| {
        let body = json!({"text": text, "front": "Finder", "is_over": is_over}).to_string();
        let reply = asked(addr, "POST", "/order", TOKEN, &body);
        assert!(reply.starts_with("HTTP/1.1 200 "), "{reply}");
        serde_json::from_str::<Value>(reply.split_once("\r\n\r\n").unwrap().1).unwrap()
    };
    assert_eq!(order("what is the weather", true), json!({}));
    assert_eq!(order("search the web for hedgehogs", false), json!({"more": true}));
    let text = "Search the web for hedgehogs, and tell me what they eat.";
    let known = order(text, true);
    assert_eq!((known["rest"].as_str(), known["id"].as_u64()), (Some("tell me what they eat."), Some(1)));
    assert_eq!(known["doing"], "Searching the web for hedgehogs");
    crate::hub::lock(&DESKTOP).got.clear();
    let done = acts(addr, "X-Eyeline-Session: bar\r\n", &known["steps"]);
    assert!(done.starts_with("HTTP/1.1 200 "), "{done}");
    let got = crate::hub::lock(&DESKTOP).got.clone();
    assert_eq!(got, ["Browser got opened https://www.google.com/search?q=hedgehogs"]);
    for (headers, body, status) in [("", "{\"text\": \"x\"}", 401), (TOKEN, "{}", 400), (TOKEN, "x", 400)] {
        assert!(asked(addr, "POST", "/order", headers, body).starts_with(&format!("HTTP/1.1 {status} ")), "{body}");
    }
    app.input.end();
}

#[test]
fn over_http_a_sentence_presses_what_it_means_on_the_screen() {
    use crate::hub::lock;
    use crate::input::driver::{DESKTOP, desktop};
    use crate::input::tests::{TOKEN, acts, asked, served};
    use crate::quiet::desk::Part;
    use crate::quiet::{Facts, Kind, Rect};
    let _turn = desktop(&[("Finder", 0..2020)]);
    let part = |role: &str, label: &str, inside, y: f64, h: f64| {
        let frame = Rect { x: 100.0, y, w: 400.0, h };
        let facts = Facts { role: role.into(), label: label.into(), enabled: true, frame, ..Facts::default() };
        Part { pid: 1, inside, facts, kind: Some(Kind::Native), can: &["AXPress"], ..Part::default() }
    };
    let window = part("AXWindow", "Downloads", 0, 50.0, 500.0);
    let buttons = ["Preferences", "Download", "Delete"].into_iter().zip([60.0, 100.0, 140.0]);
    lock(&DESKTOP).parts = [Part::default(), window]
        .into_iter()
        .chain(buttons.map(|(label, y)| part("AXButton", label, 1, y, 30.0)))
        .collect();
    let (app, addr) = served("presses");
    let order = |text: &str, is_over: bool, presses: bool| {
        let body = json!({"text": text, "front": "Finder", "is_over": is_over, "presses": presses}).to_string();
        let reply = asked(addr, "POST", "/order", TOKEN, &body);
        assert!(reply.starts_with("HTTP/1.1 200 "), "{reply}");
        serde_json::from_str::<Value>(reply.split_once("\r\n\r\n").unwrap().1).unwrap()
    };
    let text = "Go to the settings.";
    assert_eq!(order(text, true, false), json!({}), "an older eye gets what it knows");
    assert_eq!(order(text, false, true), json!({"more": true}));
    let known = order(text, true, true);
    assert_eq!((&known["doing"], &known["done"]), (&json!("Clicking Preferences"), &json!("clicked “Preferences”")));
    assert_eq!(order("Delete it.", true, true), json!({}));
    let does = |known: &Value| {
        let done = acts(addr, "X-Eyeline-Session: bar\r\n", &known["steps"]);
        assert!(done.starts_with("HTTP/1.1 200 "), "{done}");
    };
    does(&known);
    // By its own name it is pressed before they have finished. The eye asks about that name again, since only the end is certain.
    let known = order("Go to the preferences.", false, true);
    assert_eq!((&known["done"], &known["rest"]), (&json!("clicked “Preferences”"), &json!("the preferences.")));
    assert_eq!(known["again"], true);
    does(&known);
    assert_eq!(order("the preferences.", false, true), json!({"more": true}));
    let known = order("the preferences page.", true, true);
    assert_eq!((&known["done"], &known["rest"]), (&json!("nothing more"), &json!("")));
    does(&known);
    assert_eq!(
        order("the preferences page.", true, true)["done"],
        "clicked “Preferences”",
        "that was another sentence"
    );
    assert_eq!(order("and tell me what is new", true, true), json!({}));
    app.input.end();
}

#[test]
fn what_the_ai_did_over_http_is_done_without_it_the_next_time_until_somebody_says_it_was_wrong() {
    use crate::hub::lock;
    use crate::input::driver::{DESKTOP, desktop};
    use crate::input::tests::{TOKEN, acts, asked, served};
    use crate::quiet::desk::Part;
    use crate::quiet::{Facts, Kind, Rect};
    let _turn = desktop(&[("Finder", 0..2020), ("Spotify", 0..2020)]);
    let frame = |y: f64, h: f64| Rect { x: 100.0, y, w: 400.0, h };
    let part = |role: &str, label: &str, inside, frame| {
        let facts = Facts { role: role.into(), label: label.into(), enabled: true, frame, ..Facts::default() };
        Part { pid: 2, inside, facts, kind: Some(Kind::Native), ..Part::default() }
    };
    let search = Part {
        sets: &["AXFocused", "AXSelectedText", "AXValue"],
        ..part("AXSearchField", "Search Spotify", 1, frame(60.0, 30.0))
    };
    lock(&DESKTOP).parts = vec![Part::default(), part("AXWindow", "Spotify", 0, frame(50.0, 500.0)), search];
    let (app, addr) = served("routines");
    let ask = |path: &str, body: Value| {
        let reply = asked(addr, "POST", path, TOKEN, &body.to_string());
        assert!(reply.starts_with("HTTP/1.1 200 "), "{reply}");
        serde_json::from_str::<Value>(reply.split_once("\r\n\r\n").unwrap().1).unwrap()
    };
    let order = |text: &str| ask("/order", json!({"text": text, "front": "Finder", "is_over": true}));
    let act = |who: &str, steps: Value| {
        let done = acts(addr, &format!("X-Eyeline-Session: {who}\r\n"), &json!({"actions": steps, "check": false}));
        assert!(done.starts_with("HTTP/1.1 200 "), "{done}");
    };
    assert_eq!(order("Search Spotify for Daft Punk."), json!({}));
    // What another AI does meanwhile has nothing to do with it.
    act("other", json!([{"type": "key", "key": "n", "app": "Finder"}]));
    act("eye-1", json!([{"type": "open_app", "app": "Spotify", "front": true}]));
    act("eye-1", json!([{"type": "type", "name": "Search Spotify", "text": "Daft Punk\n", "app": "Spotify"}]));
    let done = json!({"text": "Search Spotify for Daft Punk.", "reply": "Done."});
    assert_eq!(ask("/order/learn", done.clone()), json!({"learnt": true}));
    assert_eq!(ask("/order/learn", done), json!({"learnt": false}), "once is enough");
    let known = order("search Spotify for hedgehogs");
    assert_eq!((known["steps"].as_array().unwrap().len(), &known["rest"]), (2, &json!("")));
    assert_eq!(known["doing"], "Search Spotify for hedgehogs");
    assert_eq!(known["done"], "opened Spotify, typed \"hedgehogs\"");
    lock(&DESKTOP).got.clear();
    act("bar", known["steps"].clone());
    let got = lock(&DESKTOP).got.clone();
    assert!(got.iter().any(|got| got.contains("hedgehogs")), "{got:?}");
    ask("/order/wrong", json!({}));
    assert_eq!(order("search Spotify for hedgehogs"), json!({}));
    ask("/order/wrong", json!({"all": true}));
    app.input.end();
}

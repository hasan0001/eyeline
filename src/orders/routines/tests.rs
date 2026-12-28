//! What is learnt from the AI, what is not, and what never gets onto the disk.

use super::*;
use crate::hand::Called;
use crate::input::{Mode, Step};

fn did(app: &str, what: Do) -> Seen {
    let step = Step { window: None, app: Some(app.into()), modifiers: Vec::new(), mode: Mode::Auto, what };
    Seen { step, app: app.into(), on: None, is_search: false, is_secret: false, is_quiet: true }
}

fn opens(app: &str) -> Seen {
    did(app, Do::OpenApp { front: true })
}

fn waits() -> Seen {
    did("", Do::Wait(Duration::from_millis(800)))
}

fn key(app: &str, key: &str, command: bool) -> Seen {
    let mut seen = did(app, Do::Key(key.into()));
    seen.step.modifiers = if command { vec![Modifier::Meta] } else { Vec::new() };
    seen
}

fn clicks(app: &str, role: &'static str, label: &str) -> Seen {
    let click = Do::Click { at: Place::At((5.0, 5.0)), button: Button::Left, count: 1 };
    Seen { on: Some(Called { role, label: label.into() }), ..did(app, click) }
}

/// Into a field at a place.
fn types(app: &str, label: &str, text: &str) -> Seen {
    let types = Do::Type { into: Some(Place::At((5.0, 5.0))), text: text.into() };
    let on = Some(Called { role: "field", label: label.into() });
    Seen { on, is_search: label.contains("Search"), ..did(app, types) }
}

/// Into whatever has the keyboard, which is an address or search field.
fn types_there(app: &str, text: &str) -> Seen {
    Seen { is_search: true, ..did(app, Do::Type { into: None, text: text.into() }) }
}

fn learn(all: &Routines, text: &str, reply: &str, seen: Vec<Seen>) -> bool {
    let record = Record::default();
    record.begin(Some(text.into()), Some("Notes".into()));
    seen.into_iter().for_each(|one| record.add(one));
    all.learn(text, reply, &record)
}

/// The steps for a sentence, with this app in front.
fn known(all: &Routines, text: &str, front: &str) -> Option<Value> {
    all.known(text, &words::split(text), Some(front)).map(|fit| json!(fit.steps))
}

fn one(text: &str, reply: &str, seen: Vec<Seen>) -> Option<Routine> {
    let all = Routines::default();
    learn(&all, text, reply, seen).then(|| lock(&all.kept).all.remove(0))
}

fn spotify(words: &str) -> Vec<Seen> {
    vec![opens("Spotify"), waits(), types("Spotify", "Search in Spotify", &format!("{words}\n"))]
}

#[test]
fn the_same_order_with_other_words_needs_no_ai_the_next_time() {
    let all = Routines::default();
    assert!(learn(&all, "Hey, can you search Spotify for Daft Punk, please?", "Done.", spotify("daft punk")));
    let steps = known(&all, "search Spotify for The Knife", "Safari").unwrap();
    assert_eq!(
        steps,
        json!([
            {"type": "open_app", "app": "Spotify", "front": true},
            {"type": "wait", "ms": 800},
            {"type": "type", "app": "Spotify", "name": "Search in Spotify", "role": "field", "text": "The Knife\n"},
        ])
    );
    // Until the sentence is over the AI does not begin with it.
    let could = |text: &str| all.could_be(&words::split(text), None);
    assert!(could("search") && could("search Spotify") && could("please search Spotify for hedge"));
    assert!(!could("search my notes") && !could("") && !could("what is Spotify"));
    for text in [
        "search Spotify for it",
        "search Spotify",
        "search Spotify for cats and play the first one",
        "search Netflix for cats",
        "don't search Spotify for cats",
        "search Spotify for cats, no, dogs",
    ] {
        assert_eq!(known(&all, text, "Safari"), None, "{text}");
    }
}

/// "Skip" comes some seconds into the film, and this time perhaps later than the last.
#[test]
fn what_had_to_be_waited_for_gets_its_time_again() {
    let comes = |app: &str, label: &str, seconds: Option<u64>| {
        let within = seconds.map(Duration::from_secs);
        let at = Place::Named { name: label.into(), role: None, within, came: None };
        let what = Do::Click { at, button: Button::Left, count: 1 };
        Seen { on: Some(Called { role: "button", label: label.into() }), ..did(app, what) }
    };
    let all = Routines::default();
    let film = |seconds| vec![comes("Helium", "Skip", seconds)];
    assert!(learn(&all, "Press skip", "Done.", film(Some(12))));
    // It was there at once, and that is no other order.
    assert!(learn(&all, "Press skip", "Done.", film(None)));
    let click = |name: &str| json!({"type": "click", "name": name, "role": "button", "app": "Helium"});
    let mut skip = click("Skip");
    skip["within"] = json!(12.0);
    assert_eq!(known(&all, "Press skip", "Notes"), Some(json!([skip])));
    assert!(learn(&all, "Press skip", "Done.", film(Some(20))));
    skip["within"] = json!(20.0);
    assert_eq!(known(&all, "Press skip", "Notes"), Some(json!([skip])));
    // The engine takes it as it is written down.
    assert!(crate::input::parse_items(&skip).is_ok());
    // Another button is another order, whatever its time.
    assert!(learn(&all, "Press skip", "Done.", vec![comes("Helium", "Mute", Some(20))]));
    assert_eq!(known(&all, "Press skip", "Notes"), None);
    // And so does a text that waits for its field.
    let into = Place::Named { name: "Search".into(), role: None, within: Some(Duration::from_secs(5)), came: None };
    let mut types = types("Mail", "Search", "cats\n");
    types.step.what = Do::Type { into: Some(into), text: "cats\n".into() };
    assert_eq!(one("search Mail for cats", "Done.", vec![types]).unwrap().steps[0]["within"], 5.0);
}

#[test]
fn what_only_opens_is_found_in_other_words_too_unless_they_say_something_else() {
    let all = Routines::default();
    let opens = |url: &str| vec![did("Helium", Do::Open { which: Which::Page(url.into()), front: true })];
    learn(&all, "I need to open Reefhub on in browser.", "Done.", opens("https://reefhub.example/"));
    learn(&all, "Open the tide watch test.", "Done.", opens("https://tides.example/test"));
    learn(&all, "Open the calendar.", "Done.", opens("https://dates.example/"));
    learn(&all, "Look for red shoes in the shop.", "Done.", opens("https://shop.example/find?q=red+shoes"));
    learn(
        &all,
        "Open the harbour notes.",
        "Done.",
        vec![opens("https://harbour.example/").remove(0), key("Helium", "f", true)],
    );
    let alike = |text: &str| {
        let fit = all.alike(text, &words::split(text), Some("Notes"))?;
        Some(fit.steps[0]["url"].as_str().unwrap().to_string())
    };
    for (text, url) in [
        ("Go to Reefhub.", "https://reefhub.example/"),
        ("Can you pull up Reefhub in my browser?", "https://reefhub.example/"),
        ("Take me to the tide watch test.", "https://tides.example/test"),
        ("Show me my calendar.", "https://dates.example/"),
    ] {
        assert_eq!(alike(text).as_deref(), Some(url), "{text}");
    }
    for text in [
        "Open Reefhub Desktop.",
        "Open the Reefhub page of Ann.",
        "Close the calendar.",
        "Turn off the calendar.",
        "Open the last calendar.",
        "Don't open Reefhub.",
        "Open the calendar or the notes.",
        "What is Reefhub?",
        "Do the tide watch test.",
        "Take me to the tide watch.",
        "Run the tide watch test.",
        "Start the tide watch test.",
        "Go to the test.",
        "Open the typing test.",
        "Show me red shoes in the shop.",
        "Go to the harbour notes.",
        "Open it.",
        "Reefhub.",
    ] {
        assert_eq!(alike(text), None, "{text}");
    }
}

/// The narrower page is not the one that they mean, and nobody would tell them that it is another one.
#[test]
fn who_says_less_or_another_kind_of_thing_than_was_learnt_does_not_get_that() {
    let page = || vec![did("Helium", Do::Open { which: Which::Page("https://one.example/".into()), front: true })];
    for (learnt, said) in [
        ("Open the reef tracker archive.", "Go to the reef tracker."),
        ("Open the garden plan of Tom.", "Open the garden plan."),
        ("Open the staging admin console.", "Open the admin console."),
        ("Open the harbour project invoices.", "Show me the harbour project."),
        ("Open the quarterly budget draft.", "Go to the quarterly budget."),
        ("Open Blue Harbour Desktop.", "Go to Blue Harbour."),
        ("Open Anna's travel plan.", "Open the travel plan."),
        ("Open the test garden plan.", "Go to the garden plan."),
        ("Open the garden mail.", "Go to the garden chat."),
        ("Open the garden video.", "Show me the garden document."),
        ("Open the garden folder.", "Go to the garden."),
        ("Open the letter to Tom.", "Go to the letter from Tom."),
        ("Open the reef tracker.", "Go to the reef tracker archive."),
        ("Open the reef app.", "Go to the reef page."),
        ("Open the reef tracker.", "Go to the reef tracker tab."),
        ("Open Back Garden.", "Open the garden."),
        ("Open the check in page.", "Go to the check page."),
    ] {
        let all = Routines::default();
        assert!(learn(&all, learnt, "Done.", page()), "{learnt}");
        let fit = all.alike(said, &words::split(said), Some("Notes"));
        assert!(fit.is_none(), "{learnt} ... {said}");
    }
}

/// The AI opened one page and then another one for the same words, so nobody knows which of them is right.
#[test]
fn what_once_was_something_else_is_not_taken_in_other_words_either() {
    let all = Routines::default();
    for url in ["https://a.example/", "https://b.example/"] {
        let opens = Do::Open { which: Which::Page(url.into()), front: true };
        assert!(learn(&all, "Open the reef tracker.", "Done.", vec![did("Helium", opens)]));
    }
    for text in ["Open the reef tracker.", "Go to the reef tracker.", "Show me the reef tracker."] {
        assert!(all.alike(text, &words::split(text), Some("Notes")).is_none(), "{text}");
    }
}

#[test]
fn what_only_opens_is_used_after_once_and_anything_else_after_twice() {
    let all = Routines::default();
    learn(
        &all,
        "show me my invoices",
        "Done.",
        vec![did("Finder", Do::Open { which: Which::At("/Users/ann/Invoices".into()), front: true })],
    );
    assert!(known(&all, "show me my invoices", "Safari").is_some());
    let inbox = || vec![opens("Mail"), clicks("Mail", "tab", "Inbox")];
    learn(&all, "show me the inbox of Mail", "Done.", inbox());
    assert_eq!(known(&all, "show me the inbox of Mail", "Safari"), None);
    learn(&all, "show me the inbox of Mail", "Done.", inbox());
    let steps = known(&all, "show me the inbox of mail", "Safari").unwrap();
    assert_eq!(steps[1], json!({"type": "click", "name": "Inbox", "role": "tab", "app": "Mail"}));
    // Something else for the same words: neither is certain any more.
    learn(&all, "show me the inbox of Mail", "Done.", vec![opens("Mail"), clicks("Mail", "tab", "All Mail")]);
    assert_eq!(known(&all, "show me the inbox of Mail", "Safari"), None);
}

#[test]
fn nothing_that_was_typed_is_written_down_unless_it_was_said_or_is_a_plain_address() {
    let note = |typed: &str| vec![opens("Notes"), key("Notes", "n", true), types_there("Notes", typed)];
    let part = one("write a note about the party", "Done.", note("Buy 3 bottles for Ann")).unwrap();
    assert_eq!((part.steps.len(), part.whole), (2, false));
    assert!(!serde_json::to_string(&part).unwrap().contains("bottles"));
    let page = |typed: &str| vec![opens("Helium"), key("Helium", "t", true), types_there("Helium", typed)];
    let kept = |typed: &str| one("open the studio", "Done.", page(typed)).unwrap().steps.len();
    assert_eq!(
        (
            kept("studio.example.com/videos\n"),
            kept("example.com/?token=abc\n"),
            kept("example.com/12345678\n"),
            kept("hello\n")
        ),
        (3, 2, 2, 2)
    );
    // In an address the words are written in another way.
    let url = Do::Open { which: Which::Page("https://shop.example.com/find?q=red+shoes".into()), front: true };
    let shop = one("look for red shoes in the shop", "Done.", vec![did("Helium", url)]).unwrap();
    assert_eq!(
        (shop.pattern.as_str(), &shop.steps[0]["url"]),
        ("look for {1} in shop", &json!("https://shop.example.com/find?q={1:url}"))
    );
    let all = Routines {
        kept: Mutex::new(Kept { all: vec![Routine { front: None, ..shop }], fresh: Vec::new() }),
        file: None,
    };
    let steps = known(&all, "look for hats & caps in the shop", "Helium").unwrap();
    assert_eq!(steps[0]["url"], "https://shop.example.com/find?q=hats%20%26%20caps");
}

#[test]
fn a_routine_ends_before_what_nobody_should_do_unseen() {
    let steps = |last: Seen| {
        let made = one("get the list ready", "Done.", vec![opens("Mail"), last]).unwrap();
        (made.steps.len(), made.whole)
    };
    assert_eq!(steps(clicks("Mail", "button", "Refresh")), (2, true));
    let mut secret = types("Mail", "Search", "get\n");
    secret.is_secret = true;
    let mouse = Seen { is_quiet: false, ..clicks("Mail", "button", "Refresh") };
    let place = Seen { on: None, ..clicks("Mail", "button", "Refresh") };
    let mut right = clicks("Mail", "button", "Refresh");
    right.step.what = Do::Click { at: Place::At((5.0, 5.0)), button: Button::Right, count: 1 };
    for last in [
        clicks("Mail", "button", "Send"),
        clicks("Mail", "button", "Delete forever"),
        clicks("Mail", "tab", "Inbox (3)"),
        clicks("Mail", "row", "Tom, your invoice"),
        clicks("Mail", "button", "A very long label that is the first sentence of a mail"),
        key("Mail", "w", true),
        key("Mail", "enter", false),
        key("Mail", "backspace", false),
        types("Mail", "Password", "list"),
        types("Mail", "Message", "list\n"),
        did("Mail", Do::Scroll { at: Place::Middle, dx: 0, dy: 5 }),
        opens("1Password"),
        secret,
        mouse,
        place,
        right,
    ] {
        let shown = format!("{:?} {:?}", last.step.what, last.on);
        assert_eq!(steps(last), (1, false), "{shown}");
    }
    // A row that is called as they said is another one each time they say it.
    let row =
        one("show me the mail from Tom Berg", "Done.", vec![opens("Mail"), clicks("Mail", "row", "Tom Berg")]).unwrap();
    assert_eq!((row.pattern.as_str(), &row.steps[1]["name"]), ("show me mail from {1}", &json!("{1}")));
}

#[test]
fn some_sentences_and_some_endings_teach_nothing() {
    let mail = || vec![opens("Mail"), clicks("Mail", "tab", "Inbox")];
    let is_learnt = |text: &str, reply: &str| one(text, reply, mail()).is_some();
    assert!(is_learnt("open the inbox", "Done."));
    for text in [
        "open the last mail",
        "open that again",
        "open the other inbox",
        "show me today",
        "the inbox",
        "send the mail",
        "delete the inbox",
        "buy the inbox",
        "open the inbox if there is one",
    ] {
        assert!(!is_learnt(text, "Done."), "{text}");
    }
    for reply in ["I could not find it.", "Sorry, there is no inbox.", "It didn't open."] {
        assert!(!is_learnt("open the inbox", reply), "{reply}");
    }
    let told = one("open the inbox", "Done, there are three new mails from Tom.", mail()).unwrap();
    assert!(!told.whole, "the AI had more to say");
    assert!(one("open the inbox", "Done.", vec![opens("Mail"), opens("Mail")]).is_none(), "twice the same");
    // A question may open the app that has the answer, and the AI still has to give it.
    let inbox = one("what is in the inbox?", "Done.", mail()).unwrap();
    assert_eq!((inbox.whole, inbox.steps.len()), (false, 1), "what was clicked for it is not done again");
    let question = one("What's on my calendar today?", "You have two meetings.", vec![opens("Calendar")]).unwrap();
    assert_eq!((question.whole, question.steps.len()), (false, 1));
    let empty = one(
        "what is in my calendar tomorrow",
        "Nothing tomorrow.",
        vec![opens("Calendar"), clicks("Calendar", "row", "26")],
    );
    assert_eq!(empty.map(|told| (told.whole, told.steps.len())), Some((false, 1)), "an empty calendar is an answer");
    let page = did(
        "Helium",
        Do::Open { which: Which::Page("https://calendar.example.com/day/2026/12/26".into()), front: false },
    );
    let both =
        one("what is in my calendar tomorrow", "Nothing in both.", vec![opens("Calendar"), waits(), page]).unwrap();
    assert_eq!(
        (both.whole, both.steps.len(), &both.steps[0]["app"]),
        (false, 1, &json!("Calendar")),
        "that day is over soon"
    );
    assert!(one("what's new", "Done.", (0..14).flat_map(|_| [opens("Mail"), opens("Notes")]).collect()).is_none());
}

#[test]
fn a_routine_that_does_not_name_its_app_works_only_in_the_same_one() {
    let all = Routines::default();
    let search = || vec![key("Notes", "f", true), types_there("Notes", "groceries\n")];
    for _ in 0..2 {
        learn(&all, "look for groceries", "Done.", search());
    }
    assert!(known(&all, "look for shoes", "Notes").is_some());
    assert_eq!(known(&all, "look for shoes", "Safari"), None);
}

#[test]
fn a_record_that_went_wrong_or_belongs_to_another_sentence_teaches_nothing() {
    let all = Routines::default();
    let record = Record::default();
    let begin = |text: &str| record.begin(Some(text.into()), None);
    begin("open the inbox");
    record.add(opens("Mail"));
    // The eye asks again when the sentence is over, and the AI has begun by then.
    begin("Open the inbox.");
    assert!(!all.learn("open the outbox", "Done.", &record));
    assert!(all.learn("open the inbox", "Done.", &record));
    begin("open the outbox");
    record.add(opens("Mail"));
    record.spoil();
    assert!(!all.learn("open the outbox", "Done.", &record));
    begin("open the drafts");
    record.add(opens("Mail"));
    begin("what is the weather");
    assert!(!all.learn("open the drafts", "Done.", &record));
    begin("open the drafts");
    (0..50).for_each(|i| record.add(opens(&format!("App {i}"))));
    assert!(!all.learn("open the drafts", "Done.", &record));
}

#[test]
fn what_is_learnt_lies_in_a_file_for_the_owner_alone_and_is_gone_when_they_say_so() {
    let home = std::env::temp_dir().join(format!("eyeline-routines-{}", std::process::id()));
    let file = home.join("routines.json");
    let all = Routines::read(file.clone());
    assert!(!file.exists());
    learn(&all, "search Spotify for Daft Punk", "Done.", spotify("Daft Punk"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    }
    assert!(!std::fs::read_to_string(&file).unwrap().to_lowercase().contains("punk"));
    let again = Routines::read(file.clone());
    let fit = again.known("search Spotify for cats", &words::split("search Spotify for cats"), None).unwrap();
    // Nothing was used in this run yet, so nothing can have been wrong.
    again.wrong();
    assert!(file.exists());
    again.used(&fit);
    again.wrong();
    assert!(!file.exists() && known(&again, "search Spotify for cats", "Notes").is_none());
    learn(&again, "open the inbox", "Done.", vec![opens("Mail")]);
    again.forget_all();
    assert!(!file.exists() && lock(&again.kept).all.is_empty());
    std::fs::write(&file, "[{\"pattern\": ").unwrap();
    assert!(lock(&Routines::read(file.clone()).kept).all.is_empty());
    assert!(!file.exists() && file.with_extension("json.broken").exists());
    // Those that were used longest ago make room.
    let all = Routines::read(file);
    let old = |i: u64| Routine {
        pattern: format!("open thing{i}"),
        steps: vec![json!({"type": "open_app"})],
        whole: true,
        right: 1,
        front: None,
        used: i,
    };
    lock(&all.kept).all = (0..300).map(old).collect();
    learn(&all, "open the inbox", "Done.", vec![opens("Mail")]);
    let kept = lock(&all.kept);
    assert_eq!(
        (kept.all.len(), kept.all.iter().any(|r| r.used == 0), kept.all.iter().any(|r| r.used == 1)),
        (300, false, true)
    );
    drop(kept);
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn the_ai_gets_a_hint_of_one_routine_that_is_much_alike() {
    let all = Routines::default();
    learn(&all, "search Spotify for Daft Punk", "Done.", spotify("Daft Punk"));
    let hint = |text: &str| all.hint(&words::split(text));
    let told = hint("search in Spotify for something for the evening").unwrap();
    assert!(
        told.starts_with("(This worked before for \"search spotify for {1}\": act {\"actions\":[")
            && told.ends_with(".)"),
        "{told}"
    );
    assert!(told.chars().count() <= 500 && told.contains("Search in Spotify"));
    assert_eq!((hint("play something on Spotify"), hint("search my notes"), hint("")), (None, None, None));
}

#[test]
fn other_letters_than_english_ones_are_kept_as_they_were_said() {
    let all = Routines::default();
    learn(&all, "search Spotify for Björk", "Done.", spotify("Björk"));
    let steps = known(&all, "search Spotify for Sigur Rós", "Notes").unwrap();
    assert_eq!(steps[2]["text"], "Sigur Rós\n");
    let kept = lock(&all.kept).all.remove(0);
    let own = Routines::default();
    lock(&own.kept).all = vec![Routine { pattern: "öffne die {1}".into(), ..kept }];
    let told = super::super::read("Öffne die Post", true, &super::super::tests::nowhere(), &own);
    assert!(matches!(told, super::super::Reading::Known(known) if known.doing == "Öffne die Post"));
}

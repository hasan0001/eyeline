use super::fakes::{key, open_app};
use crate::apps::{Apps, Match};
use crate::folders::{Usual, ranked};
use crate::reflexes::{Moment, Reading, Reflexes, Rest};
use crate::{Deed, Folder, System, Thing, Things};

const INSTALLED: &[&str] = &[
    "Mail",
    "Notes",
    "Music",
    "Finder",
    "Calendar",
    "Safari",
    "Slack",
    "Google Chrome",
    "Google Drive",
    "Figma",
    "zoom.us",
    "Terminal",
    "Visual Studio Code",
    "Adobe After Effects 2026",
    "DaVinci Resolve",
    "System Settings",
    "Photos",
    "Photo Booth",
    "ClickUp",
    "WhatsApp",
];

pub fn apps(installed: &[&str]) -> Apps {
    Apps::new(&installed.iter().map(|app| app.to_string()).collect::<Vec<_>>())
}

fn thing(label: &str, role: &str, id: u64, x: f64) -> Thing {
    let (label, role) = (label.into(), role.into());
    Thing { id, role, label, x, y: 10.0, w: 80.0, h: 20.0, enabled: true, ..Thing::default() }
}

fn things(elements: impl Into<Vec<Thing>>) -> Option<Things> {
    Some(Things { elements: elements.into(), ..Things::default() })
}

fn mail() -> Vec<Thing> {
    let mut all: Vec<Thing> = [
        ("Inbox", "row"),
        ("Archive", "button"),
        ("Reply", "button"),
        ("Delete", "button"),
        ("New Message", "button"),
        ("Clip 1", "button"),
        ("Clip 2", "button"),
        ("Send", "button"),
        ("Stop", "button"),
        ("Flag", "button"),
        ("Save", "button"),
        ("Save As", "button"),
        ("Details", "button"),
        ("Details", "button"),
        ("Pricing", "tab"),
        ("Message Board | Dashboard", "tab"),
        ("Search", "field"),
    ]
    .into_iter()
    .zip(1..)
    .map(|((label, role), id)| thing(label, role, id, id as f64 * 100.0))
    .collect();
    all[9].enabled = false;
    all[16].focused = true;
    all
}

/// Somebody at a Mac with a mail program in front of them.
struct Reader(Reflexes);

impl Reader {
    fn new() -> Reader {
        Reader::seeing(things(mail()))
    }

    fn seeing(things: Option<Things>) -> Reader {
        let mut reflexes = Reflexes::new(System::Mac, apps(INSTALLED));
        reflexes.see(things);
        Reader(reflexes)
    }

    fn with_folders(name: &str, paths: &[&str]) -> Reader {
        let mut reader = Reader::new();
        let folders = paths.iter().map(|path| Folder { path: path.to_string(), used: 0 }).collect();
        reader.0.folders.insert(name.into(), folders);
        reader
    }

    fn having_acted() -> Reader {
        let mut reader = Reader::new();
        reader.0.has_acted = true;
        reader
    }

    fn read(&self, text: &str, moment: Moment) -> Reading {
        self.0.read(text, moment, 0, None)
    }

    fn deeds(&self, text: &str, moment: Moment) -> Vec<Deed> {
        self.read(text, moment).steps.into_iter().map(|step| step.reflex.deed).collect()
    }
}

/// What the eye would do after these words, and what becomes of the rest of them.
fn read(text: &str, moment: Moment) -> Reading {
    Reader::new().read(text, moment)
}

fn deeds(text: &str, moment: Moment) -> Vec<Deed> {
    Reader::new().deeds(text, moment)
}

fn clicks(text: &str, moment: Moment) -> Vec<u64> {
    let click = |deed| if let Deed::Click(thing) = deed { Some(thing.id) } else { None };
    deeds(text, moment).into_iter().filter_map(click).collect()
}

fn only(rest: Rest) -> Reading {
    Reading { steps: Vec::new(), rest }
}

#[test]
fn opens_an_app() {
    for (said, app) in [
        ("Open Notes", "Notes"),
        ("open up Slack.", "Slack"),
        ("Okay, can you please open Mail for me?", "Mail"),
        ("Switch to Figma", "Figma"),
        ("Go to Safari, please", "Safari"),
        ("Launch after effects", "Adobe After Effects 2026"),
        ("open resolve", "DaVinci Resolve"),
        ("Open Chrome", "Google Chrome"),
        ("open vs code", "Visual Studio Code"),
        ("Bring up Finder", "Finder"),
        ("Open zoom", "zoom.us"),
        ("Open the Calendar app", "Calendar"),
        ("open settings", "System Settings"),
        ("Switch 2 Slack", "Slack"),
        ("open figman", "Figma"),
        ("Open click up", "ClickUp"),
        ("Open What's App", "WhatsApp"),
        ("Open note", "Notes"),
    ] {
        assert_eq!(deeds(said, Moment::Breath), [open_app(app)], "{said}");
        assert_eq!(read(said, Moment::Breath).rest, Rest::Nothing, "{said}");
        assert_eq!(deeds(said, Moment::Over), [open_app(app)], "{said}");
    }
}

#[test]
fn a_tab_is_closed_and_a_next_step_is_a_tab() {
    for said in ["Close this tab", "close the tab", "Okay, close that tab please", "Close tab"] {
        assert_eq!(deeds(said, Moment::Pause), [key("w", &["meta"])], "{said}");
    }
    assert!(deeds("Close the tab with the invoice", Moment::Over).is_empty(), "it is another one");
    assert_eq!(deeds("Next step", Moment::Over), deeds("Next tab", Moment::Over));
    assert_eq!(deeds("Next step", Moment::Over).len(), 1);
    let busy = Reader::having_acted();
    assert!(busy.deeds("Next step", Moment::Over).is_empty(), "of what the AI is doing");
}

#[test]
fn waits_for_the_whole_name() {
    assert_eq!(read("Open Google", Moment::Speaking).rest, Rest::More);
    assert!(deeds("Open Google", Moment::Pause).is_empty());
    assert_eq!(deeds("Open Google Drive", Moment::Breath), [open_app("Google Drive")]);
    assert_eq!(read("Open Google", Moment::Over).rest, Rest::Ai, "Chrome or Drive, who knows");
    assert_eq!(read("Open", Moment::Breath).rest, Rest::More);
    assert!(deeds("Open photo", Moment::Pause).is_empty(), "Photo Booth");
}

#[test]
fn does_the_first_thing_while_the_sentence_goes_on() {
    assert!(deeds("Open Notes", Moment::Speaking).is_empty(), "it could go on: from Tom");
    assert_eq!(read("Open Notes and", Moment::Speaking).rest, Rest::More);
    for (said, moment) in
        [("Open Notes and write", Moment::Speaking), ("Open Notes and write hello to Tom.", Moment::Over)]
    {
        assert_eq!(deeds(said, moment), [open_app("Notes")], "{said}");
        assert_eq!(read(said, moment).rest, Rest::Ai, "{said}");
    }
}

#[test]
fn does_one_thing_after_the_other() {
    assert_eq!(deeds("Open Notes and Mail", Moment::Over), [open_app("Notes"), open_app("Mail")]);
    let two = [open_app("Safari"), key("t", &["meta"])];
    assert_eq!(deeds("Open Safari, then open a new tab.", Moment::Over), two);
    assert_eq!(deeds("Go back and open Slack", Moment::Over), [key("[", &["meta"]), open_app("Slack")]);
    let after = |text: &str| Reader::new().0.read(text, Moment::Over, 2, None);
    let rest = after("Go back and open Slack").steps;
    assert_eq!(rest.len(), 1, "the first is done");
    assert_eq!(rest[0].reflex.deed, open_app("Slack"));
    assert_eq!(after("Open Notes, please. Thank you."), only(Rest::Nothing));
    assert_eq!(deeds("Open Notes and mail it to Tom", Moment::Over), [open_app("Notes")]);
    assert_eq!(deeds("Open Notes and mail", Moment::Breath), [open_app("Notes")], "it to Tom, perhaps");
}

#[test]
fn scrolls() {
    for (said, steps) in [
        ("Scroll down", 10),
        ("scroll up.", -10),
        ("Scroll down a little", 3),
        ("scroll up a bit", -3),
        ("Scroll to the top", -1000),
        ("Scroll all the way down to the bottom of the page.", 1000),
        ("Go to the bottom", 1000),
        ("scroll down the page please", 10),
        ("Can you scroll down?", 10),
        ("scroll town", 10),
        ("Scroll down some more", 10),
    ] {
        assert_eq!(deeds(said, Moment::Breath), [Deed::Scroll(steps)], "{said}");
    }
}

#[test]
fn keeps_going() {
    let mut reader = Reader::new();
    reader.0.last_scroll = -10;
    let more = reader.read("Keep going", Moment::Breath);
    assert_eq!((&more.steps[0].reflex.deed, more.steps[0].reflex.goes_on), (&Deed::Scroll(-5), true));
    assert_eq!(deeds("Keep scrolling", Moment::Breath), [Deed::Scroll(5)]);
    assert_eq!(read("Keep going", Moment::Over).rest, Rest::Ai, "nothing scrolls, so it means something else");
    assert!(deeds("keep in mind that Tom is away", Moment::Over).is_empty());
}

#[test]
fn presses_the_keys() {
    for (said, name, held) in [
        ("Go back", "[", &["meta"][..]),
        ("go forward please", "]", &["meta"]),
        ("New tab.", "t", &["meta"]),
        ("open a new tab", "t", &["meta"]),
        ("Next tab", "tab", &["ctrl"]),
        ("go to the previous tab", "tab", &["ctrl", "shift"]),
        ("Zoom in", "=", &["meta"]),
        ("zoom out a bit", "-", &["meta"]),
        ("Copy that", "c", &["meta"]),
        ("Undo", "z", &["meta"]),
        ("Select all.", "a", &["meta"]),
        ("Pause the video", "playpause", &[]),
        ("play", "playpause", &[]),
    ] {
        assert_eq!(deeds(said, Moment::Pause), [key(name, held)], "{said}");
    }
}

#[test]
fn waits_when_a_sentence_could_go_on() {
    for said in ["Go back", "Copy", "Play", "Undo", "Zoom in", "Select all"] {
        assert_eq!(read(said, Moment::Breath), only(Rest::More), "{said}");
    }
    for said in [
        "Go back to the inbox",
        "Copy the link",
        "Play some music",
        "Undo the last two changes in Figma",
        "Zoom in on her face",
        "Select all mails from Ana",
    ] {
        assert_eq!(read(said, Moment::Over), only(Rest::Ai), "{said}");
    }
}

#[test]
fn leaves_undo_to_the_ai_after_something_was_done() {
    assert_eq!(Reader::having_acted().read("Undo that", Moment::Over), only(Rest::Ai));
}

#[test]
fn clicks_what_has_this_name() {
    for (said, id) in [
        ("Click Archive", 2),
        ("click on the archive button", 2),
        ("Press new message", 5),
        ("Click in box", 1),
        ("ClickInbox", 1),
        ("ClickNewMessage", 5),
        ("Tap on Inbox please", 1),
        ("hid archive", 2),
        ("Click 'Archive'.", 2),
        ("Can you click on Inbox for me?", 1),
    ] {
        assert_eq!(clicks(said, Moment::Breath), [id], "{said}");
    }
    assert!(clicks("Open inbox", Moment::Breath).is_empty());
}

#[test]
fn leaves_two_of_the_same_to_the_ai() {
    assert_eq!(read("Click details", Moment::Over), only(Rest::Ai));
    assert!(deeds("Click clip", Moment::Breath).is_empty());
    assert_eq!(read("Click clip", Moment::Over).rest, Rest::Ai);
    assert_eq!(read("Click clip two", Moment::Over).rest, Rest::Ai, "Clip 1 is one slip away");
    let mut more = mail();
    more.push(thing("Archives", "button", 30, 3000.0));
    let reader = Reader::seeing(things(more));
    let rest = reader.read("Click archive", Moment::Over);
    assert_eq!(rest, only(Rest::Ai), "one of them was misheard, perhaps");
    // The text on a button is no second thing.
    let button = thing("Archive", "button", 1, 100.0);
    let reader = Reader::seeing(things([button.clone(), thing("Archive", "text", 2, 110.0)]));
    assert_eq!(reader.deeds("Click archive", Moment::Over), [Deed::Click(button)]);
}

#[test]
fn a_tab_is_often_heard_as_a_time() {
    assert_eq!(deeds("Next time.", Moment::Over), [key("tab", &["ctrl"])]);
    assert_eq!(deeds("Open a new time.", Moment::Over), [key("t", &["meta"])]);
    assert_eq!(deeds("Go to the next time", Moment::Pause), [key("tab", &["ctrl"])]);
    for said in ["Next time", "New time"] {
        assert!(deeds(said, Moment::Pause).is_empty(), "{said}");
    }
    for said in ["Next time we should call him.", "Open a new time slot.", "Previous times were better."] {
        assert!(deeds(said, Moment::Over).is_empty(), "{said}");
    }
    let inbox = thing("Inbox", "tab", 2, 500.0);
    let reader = Reader::seeing(things([thing("Message Board", "tab", 1, 100.0), inbox.clone()]));
    assert_eq!(reader.deeds("Go to the inbox time.", Moment::Over), [Deed::Click(inbox)]);
    assert!(reader.deeds("Go to the meeting time.", Moment::Over).is_empty());
}

#[test]
fn waits_for_a_longer_name() {
    assert!(clicks("Click save", Moment::Breath).is_empty());
    assert_eq!(clicks("Click save", Moment::Over), [11]);
    assert_eq!(clicks("Click save as", Moment::Breath), [12]);
}

#[test]
fn asks_what_is_on_the_screen_only_for_a_click() {
    let blind = |said: &str, moment| Reader::seeing(None).read(said, moment).rest;
    assert_eq!(blind("Click", Moment::Speaking), Rest::NeedsThings);
    // It takes long to say, and where it goes is only needed at its end.
    assert_eq!(blind("Type hello", Moment::Speaking), Rest::More);
    assert_eq!(blind("Type hello", Moment::Pause), Rest::NeedsThings);
    for said in ["Scroll down", "Open Notes", "What does Tom want", "Go back", "I think we should click"] {
        assert_ne!(blind(said, Moment::Pause), Rest::NeedsThings, "{said}");
    }
}

#[test]
fn switches_the_tab() {
    assert_eq!(clicks("Go to the pricing tab", Moment::Breath), [15]);
    assert_eq!(clicks("Switch to pricing", Moment::Breath), [15]);
    assert_eq!(clicks("Go to my dashboard tab", Moment::Breath), [16]);
    assert!(deeds("Go to the tab", Moment::Over).is_empty());
    assert_eq!(read("Go to the first tab", Moment::Over), only(Rest::Ai));
}

#[test]
fn a_place_on_the_screen_can_have_the_name_of_an_app() {
    let page = Reader::seeing(things([thing("Photos", "link", 1, 0.0)]));
    assert_eq!(page.read("Go to photos", Moment::Over), only(Rest::Ai));
    assert_eq!(Reader::seeing(None).read("Go to photos", Moment::Breath).rest, Rest::NeedsThings);
    assert_eq!(page.deeds("Switch to Photos", Moment::Breath), [open_app("Photos")]);
}

#[test]
fn opens_a_folder() {
    let needs = |name: &str| Rest::NeedsFolder(name.into());
    assert_eq!(read("Open my invoices folder", Moment::Breath).rest, needs("invoices"));
    assert_eq!(read("Go to my", Moment::Speaking).rest, Rest::More);
    let reader = Reader::with_folders("karla ads", &["/Work/Karla/Karla Ads"]);
    let ads = Deed::OpenFolder("/Work/Karla/Karla Ads".into());
    assert_eq!(reader.deeds("Go to my Karla Ads folder.", Moment::Breath), [ads]);
    let two = Reader::with_folders("ads", &["/Work/Karla/Ads", "/Old/Ads"]);
    let says = two.read("Open the ads folder", Moment::Over).steps[0].reflex.says.clone();
    assert_eq!(says.as_deref(), Some("I opened the Ads folder in Karla."));
    assert_eq!(Reader::with_folders("ads", &[]).read("Open the ads folder", Moment::Over), only(Rest::Ai));
    assert_eq!(read("Open my downloads", Moment::Breath).rest, needs("downloads"));
    assert_eq!(read("Open the folder", Moment::Over), only(Rest::Ai));
}

#[test]
fn types_into_the_field_in_front() {
    for (said, typed) in [
        ("Type hello world.", "hello world"),
        ("type Is it ready?", "Is it ready?"),
        ("Type we can meet and talk", "we can meet and talk"),
        ("Type the Wi-Fi is very very slow.", "the Wi-Fi is very very slow"),
    ] {
        assert_eq!(deeds(said, Moment::Over), [Deed::Type(typed.into())], "{said}");
        assert!(deeds(said, Moment::Pause).is_empty(), "nobody knows yet how long the text is");
    }
}

#[test]
fn types_only_where_it_is_safe() {
    let types = |said: &str, field: &str, focused| {
        let field = Thing { focused, ..thing(field, "field", 1, 0.0) };
        Reader::seeing(things([field])).deeds(said, Moment::Over)
    };
    assert_eq!(types("Type hello", "Name", true), [Deed::Type("hello".into())]);
    assert!(types("Type hello", "Password", true).is_empty());
    assert!(types("Type 4242", "Card number", true).is_empty());
    assert!(types("Type hello", "Name", false).is_empty(), "nobody knows where");
    assert!(types("Type hello and press enter", "Name", true).is_empty());
    assert!(types("Type hello in the search box", "Name", true).is_empty());
    // The engine calls the tab that is chosen in a browser focused too.
    let (chosen, name) = (thing("Inbox", "tab", 1, 0.0), thing("Name", "field", 2, 0.0));
    let browser = [Thing { focused: true, ..chosen }, Thing { focused: true, ..name }];
    assert_eq!(Reader::seeing(things(browser)).deeds("Type hello", Moment::Over), [Deed::Type("hello".into())]);
    let only_tab = Thing { focused: true, ..thing("Inbox", "tab", 1, 0.0) };
    assert!(Reader::seeing(things([only_tab])).deeds("Type hello", Moment::Over).is_empty());
}

#[test]
fn leaves_the_rest_alone() {
    for said in [
        // A question, a story, something else.
        "How do I open Mail?",
        "What app should I use?",
        "I was talking about Notes",
        "I don't want Finder",
        "Don't scroll down",
        "don't click archive",
        "I couldn't click archive",
        "Never open Slack",
        "She said open Notes",
        "Show me the screenshots in Finder",
        "Put this in Notes",
        "Do you think I should open Slack?",
        "Notes",
        "Slack is slow today",
        "We scroll down too much",
        "Scrolling is hard",
        "What happens when I click archive",
        "The next tab is broken",
        "I want to go back to Berlin",
        // Something that follows changes it.
        "Open Notes or Mail",
        "Open mail from Ana",
        "Open the mail from Ana",
        "Switch to Finder if Notes is open",
        "Open Notes unless it is open",
        "Click archive but not yet",
        "Open Slack, no, Mail",
        "Go back and forth",
        "Scroll down to the pricing table",
        "Click here",
        "Click it",
        "don't click here",
        "Open the folder",
        "Open the second one",
        "Click the first link",
        "Open Notes when Tom writes",
        // The AI asks first.
        "Click send",
        "Click send for me",
        "Press delete",
        "Click stop",
        "Press enter",
        "Press return",
        "Hit enter",
        "Click reply and send it",
        "Close the window",
        "Quit Slack",
        "Delete this",
        "Send it",
        "Post it",
        "Buy it",
        "Submit",
        "Confirm",
        "Type 'open Finder' and press enter",
        // Switched off.
        "Click flag",
    ] {
        for moment in [Moment::Speaking, Moment::Breath, Moment::Pause, Moment::Over] {
            assert!(deeds(said, moment).is_empty(), "{said} {moment:?}");
        }
        assert_eq!(read(said, Moment::Over).rest, Rest::Ai, "{said}");
    }
}

/// What the recogniser brings one after the other while somebody speaks.
#[test]
fn triggers_nothing_on_the_way() {
    for said in [
        "Don't open Notes and don't scroll down",
        "What does it do when I click archive and open Slack",
        "Tell Tom to open Notes and scroll down",
        "Open the mail from Ana and click archive",
        "I said click archive",
        "If you can open Slack and Notes that would be nice, but not now",
    ] {
        let all: Vec<&str> = said.split(' ').collect();
        for count in 1..=all.len() {
            let so_far = all[..count].join(" ");
            assert!(deeds(&so_far, Moment::Speaking).is_empty(), "{so_far}");
        }
    }
}

fn draft(text: Option<&str>) -> Thing {
    Thing { focused: true, value: text.map(String::from), ..thing("Message", "textarea", 9, 0.0) }
}

/// An order in so many words is the yes, once the sentence is over and there is something to send.
#[test]
fn sends_when_that_is_the_order() {
    let send = thing("Send", "button", 8, 800.0);
    let chat = Reader::seeing(things([thing("Archive", "button", 1, 300.0), draft(Some("Hello Tom")), send.clone()]));
    for said in [
        "Click send",
        "Click on send.",
        "Press the send button please",
        "Send it",
        "Okay, send it now",
        "Send the message.",
        "Send",
    ] {
        assert_eq!(chat.deeds(said, Moment::Over), [Deed::Click(send.clone())], "{said}");
        for moment in [Moment::Speaking, Moment::Breath, Moment::Pause] {
            let early = chat.read(said, moment);
            assert!(early.steps.is_empty() && early.rest != Rest::Ai, "{said} {moment:?}");
        }
    }
    for said in [
        "Send it to Tom",
        "Don't send it",
        "Send it later",
        "Click send and archive",
        "Can I send it?",
        "I will send it",
        "Send money",
    ] {
        assert!(chat.deeds(said, Moment::Over).is_empty(), "{said}");
    }
    // Nothing is written there, nobody knows what is written there, or there are two.
    let money = thing("Send money", "button", 1, 0.0);
    let second = thing("Send", "button", 12, 100.0);
    for seen in [
        vec![draft(Some("\n")), send.clone()],
        vec![draft(None), send.clone()],
        vec![Thing { focused: false, ..draft(Some("Hello Tom")) }, send.clone()],
        vec![draft(Some("Hello Tom")), send, second],
        vec![draft(Some("Hello Tom")), money],
    ] {
        let reader = Reader::seeing(things(seen));
        for said in ["Send it", "Click send"] {
            assert!(reader.deeds(said, Moment::Over).is_empty(), "{said}");
        }
    }
}

#[test]
fn types_and_then_sends() {
    let chat = Reader::seeing(things([draft(None), thing("Send", "button", 8, 800.0)]));
    for (said, text) in [
        ("Type I am late and send it.", "I am late"),
        ("Type salt and pepper and then send it please", "salt and pepper"),
    ] {
        assert_eq!(chat.deeds(said, Moment::Over).first(), Some(&Deed::Type(text.into())), "{said}");
        assert!(chat.deeds(said, Moment::Pause).is_empty(), "{said}");
    }
    for said in ["Type I am late and send it to Tom", "Type and send it"] {
        assert!(chat.deeds(said, Moment::Over).is_empty(), "{said}");
    }
}

#[test]
fn clicks_what_ends_nothing_for_good() {
    for label in ["Reply", "Done", "Cancel", "Continue", "Close", "Apply"] {
        let only = thing(label, "button", 1, 0.0);
        let reader = Reader::seeing(things([only.clone()]));
        assert_eq!(reader.deeds(&format!("Click {label}"), Moment::Over), [Deed::Click(only)], "{label}");
        assert!(reader.deeds(&format!("Click {label}"), Moment::Breath).is_empty(), "{label}");
        let link = Reader::seeing(things([thing(label, "link", 1, 0.0)]));
        assert!(link.deeds(&format!("Click {label}"), Moment::Over).is_empty(), "{label} is no button");
    }
}

#[test]
fn the_way_back_and_forward_in_a_browser_is_free() {
    let forward = thing("Forward", "button", 1, 0.0);
    let reader = Reader::seeing(things([forward.clone()]));
    assert_eq!(reader.deeds("Click forward", Moment::Over), [Deed::Click(forward)]);
}

#[test]
fn never_touches_what_sends_or_deletes() {
    for label in [
        "Send",
        "Delete",
        "Pay now",
        "Place order",
        "Post",
        "Publish",
        "Submit form",
        "Remove",
        "Quit",
        "Sign",
        "Confirm",
        "Log out",
        "Don't Save",
        "Empty Bin",
        "Send money",
        "Buy now",
        "Submit",
        "OK",
        "Allow",
        "Install",
        "SendNow",
        "Yes, delete",
        "Block contact",
        "Unfriend",
        "Unfollow",
        "Ban user",
        "Leave group",
        "Leave call",
        "Forward message",
        "Forward e-mail",
    ] {
        let reader = Reader::seeing(things([thing(label, "button", 1, 0.0)]));
        assert!(reader.deeds(&format!("Click {label}"), Moment::Over).is_empty(), "{label}");
        assert!(reader.deeds(&format!("Press the {label} button"), Moment::Over).is_empty(), "{label}");
    }
}

#[test]
fn a_short_name_that_means_two_means_neither() {
    let apps = apps(&["Google Drive", "Microsoft Drive"]);
    assert_eq!(apps.find(&["drive"]), Match::None);
    let drive = Match::App { name: "Google Drive".into(), words: 2, goes_on: false };
    assert_eq!(apps.find(&["google", "drive"]), drive);
}

#[test]
fn takes_the_folder_with_the_name_that_was_used_last() {
    let folders = |all: &[(&str, u64)]| -> Vec<Folder> {
        all.iter().map(|(path, used)| Folder { path: path.to_string(), used: *used }).collect()
    };
    let paths = |all: &[(&str, u64)], name: &str| -> Vec<String> {
        ranked(folders(all), name, System::Mac).into_iter().map(|folder| folder.path).collect()
    };
    let all = [
        ("/Users/me/Work/Karla Ads", 2),
        ("/Users/me/Work/2025/Karla", 1),
        ("/Users/me/Karla", 2),
        ("/Users/me/Library/Caches/Karla", 2),
    ];
    assert_eq!(paths(&all, "carla"), ["/Users/me/Karla", "/Users/me/Work/2025/Karla"]);
    assert_eq!(paths(&all, "carla ads"), ["/Users/me/Work/Karla Ads"]);
    assert!(paths(&all, "invoices").is_empty());
    let deep = [("/Users/me/Code/web/src/app/ads", 0), ("/Users/me/Work/ads", 0), ("/Volumes/Temp/ads", 0)];
    assert_eq!(paths(&deep, "ads"), ["/Users/me/Work/ads", "/Users/me/Code/web/src/app/ads"]);
}

#[test]
fn knows_the_usual_folders() {
    for system in [System::Mac, System::Windows, System::Linux] {
        assert_eq!(Usual::called("downloads", system), Some(Usual::Downloads));
        assert_eq!(Usual::called("invoices", system), None);
    }
    assert_eq!(Usual::called("movies", System::Mac), Some(Usual::Videos));
    assert_eq!(Usual::called("Videos", System::Windows), Some(Usual::Videos));
}

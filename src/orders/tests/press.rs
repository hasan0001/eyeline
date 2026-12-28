//! Which control on the screen a sentence means.

use super::super::named::{self, fit};
use super::super::small::{Kept, Small};
use super::super::words::{fluent, split};
use crate::quiet::elements::{Listed, Window};
use std::sync::LazyLock;

fn control(role: &str, label: &str) -> Listed {
    let role = ["button", "link", "tab", "menuitem", "menu", "checkbox", "radio", "row", "field", "slider", "combobox"]
        .into_iter()
        .find(|known| *known == role)
        .unwrap_or("field");
    let place = crate::quiet::Rect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 };
    let (value, choices) = (None, Vec::new());
    Listed { id: 0, role, label: label.into(), value, choices, place, enabled: true, focused: false, page: true }
}

pub fn page(all: &[&str]) -> Vec<Listed> {
    all.iter().map(|one| one.split_once(' ').unwrap()).map(|(role, label)| control(role, label)).collect()
}

/// The name of the one that the rules press.
fn pressed(text: &str, app: &str, controls: &[Listed]) -> Option<String> {
    fit(&fluent(split(text)), app, controls).map(|named| controls[named.at].label.clone())
}

#[rustfmt::skip]
const MAIL: &[&str] = &[
    "button Compose", "link Inbox, 12 unread", "link Starred", "link Sent", "link Drafts 3", "button Refresh", "field Search mail",
    "link Anna Weber, Lunch on Friday", "link Stripe, Your payout is on its way", "link Petra Holm, Keys", "button Preferences",
    "button Delete", "button Reply", "button Send", "button Archive", "button Report spam", "link banner-final.pdf",
];
#[rustfmt::skip]
const VIDEO: &[&str] = &[
    "link Home", "link How to sharpen a knife", "link Lisbon in 4K", "button Play (k)", "button Next (SHIFT+n)", "button Mute (m)",
    "button Subtitles/closed captions (c)", "button Full screen (f)", "button Like", "button Dislike", "button Subscribe",
    "button Skip Ad", "button Share", "button Save", "button Save",
];

#[test]
fn a_press_that_only_one_control_can_mean_needs_no_ai() {
    for (screen, text, name) in [
        (MAIL, "Open the settings, please.", "Preferences"),
        (MAIL, "Um, can you write a new email?", "Compose"),
        (MAIL, "Open the mail from Anna.", "Anna Weber, Lunch on Friday"),
        (MAIL, "Open the payout mail.", "Stripe, Your payout is on its way"),
        (MAIL, "Show me my drafts.", "Drafts 3"),
        (MAIL, "Go to the inbox.", "Inbox, 12 unread"),
        (MAIL, "Answer it.", "Reply"),
        (MAIL, "Archive this.", "Archive"),
        (MAIL, "Check for new mail.", "Refresh"),
        (MAIL, "Go to the mails I sent.", "Sent"),
        (VIDEO, "Play the one about knives.", "How to sharpen a knife"),
        (VIDEO, "Turn off the sound.", "Mute (m)"),
        (VIDEO, "Turn on the subtitles.", "Subtitles/closed captions (c)"),
        (VIDEO, "Full screen please.", "Full screen (f)"),
        (VIDEO, "Give it a thumbs up.", "Like"),
        (VIDEO, "Skip the ad.", "Skip Ad"),
    ] {
        assert_eq!(pressed(text, "Helium", &page(screen)).as_deref(), Some(name), "{text}");
    }
}

#[test]
fn the_very_word_counts_more_than_another_for_the_same() {
    let studio = page(&["button Settings", "button Preferences", "button Render"]);
    assert_eq!(pressed("Click on Settings in Studio.", "Studio", &studio).as_deref(), Some("Settings"));
    assert_eq!(pressed("Open the options.", "Studio", &studio), None, "both could be it");
}

#[test]
fn what_is_counted_is_counted() {
    #[rustfmt::skip]
    let wiki = page(&[
        "tab Article", "tab Talk", "link Home", "link History of paper", "link Bees in the city", "button Chapter 1", "button Chapter 2",
        "button Chapter 3", "link Why the sea is salty, part 5", "button Clear formatting", "button Delete chapter 2",
    ]);
    for (text, name) in [
        ("Click on the second link.", Some("History of paper")),
        ("Can you open the third link, please?", Some("Bees in the city")),
        ("Go to the second tab.", Some("Talk")),
        ("Open the first chapter.", Some("Chapter 1")),
        ("The fifth part.", Some("Why the sea is salty, part 5")),
        ("Click on part five.", Some("Why the sea is salty, part 5")),
        ("Open the ninth link.", None),
        ("Open the second chapter.", None),
        ("The second link is broken.", None),
        ("Open the first one.", None),
    ] {
        assert_eq!(pressed(text, "Wiki", &wiki).as_deref(), name, "{text}");
    }
    assert_eq!(fit(&split("Click on part five."), "Wiki", &wiki).map(|named| named.is_certain), Some(true));
    assert_eq!(fit(&split("Open part five."), "Wiki", &wiki).map(|named| named.is_certain), Some(false));
    assert!(named::may_press(&split("Remove all formatting."), &wiki, 9), "that can be undone");
}

#[test]
fn the_letter_or_number_at_the_end_says_which_one_it_is() {
    #[rustfmt::skip]
    let film = page(&[
        "row Appendix B Tide tables", "button Hide track 2", "link 5 comments", "button Lesson 1", "link 1", "link 2", "link Page setup",
        "button Blue marker",
    ]);
    for (text, name) in [
        ("Open appendix B.", Some("Appendix B Tide tables")),
        ("Open appendix a.", None),
        ("Hide track two.", Some("Hide track 2")),
        ("Hide track one.", None),
        ("Open lesson one.", Some("Lesson 1")),
        ("Click on part five.", None),
        ("Go to page two.", Some("2")),
        ("Click the blue one.", Some("Blue marker")),
    ] {
        assert_eq!(pressed(text, "Helium", &film).as_deref(), name, "{text}");
    }
}

#[test]
fn a_single_word_presses_only_what_is_called_that() {
    let photo = page(&[
        "button Crop",
        "button Print test page",
        "button Rotate",
        "button Rotate",
        "link Home",
        "button Delete",
    ]);
    for (text, name) in [
        ("Crop.", Some("Crop")),
        ("Print.", None),
        ("Rotate.", None),
        ("Home.", None),
        ("Delete.", None),
        ("Lovely.", None),
    ] {
        assert_eq!(pressed(text, "Photos", &photo).as_deref(), name, "{text}");
        assert_eq!(meant(text, "Photos", &photo).as_deref(), name, "{text}");
    }
}

#[test]
fn a_word_that_can_do_harm_does_none_in_the_name_of_a_place() {
    #[rustfmt::skip]
    let all = page(&[
        "row Windows Update", "button Update", "button Save post", "button Post", "row Mileage log March.xlsx", "button Log out",
        "tab Order history", "button Order", "link Trash 3", "button Trash", "row Spam 12", "button Spam", "button Move up", "button Move",
        "link Address book", "button Book", "button Continue watching", "button Continue", "link Activity log", "link Delete account",
        "button Find order", "button Order now", "link Order 1057, delivered", "button Order 2 more", "button Remove background",
        "button Remove photo", "link Print return label", "button Return item",
    ]);
    let may = |at: usize| named::may_press(&split("Do it"), &all, at);
    for (at, one) in all.iter().enumerate() {
        assert_eq!(may(at), at % 2 == 0, "{}", one.label);
    }
}

#[test]
fn an_order_behind_a_question_is_an_order() {
    let can = |text: &str| super::super::can_be_press(text, &fluent(split(text)));
    for text in [
        "How is my battery doing, show that page.",
        "Is there a jam, switch on the traffic.",
        "Are they in, open them.",
    ] {
        assert!(can(text), "{text}");
    }
    for text in
        ["How is my battery doing?", "What does the show cost?", "How do I open it?", "Who is Anna, and is she here?"]
    {
        assert!(!can(text), "{text}");
    }
}

#[test]
fn another_number_is_another_thing() {
    let speeds = page(&[
        "button Slow 50%",
        "button Slow 10%",
        "link Rating 16+, why",
        "button Zoom in",
        "row Invoice 2231, two pages",
    ]);
    let may = |text: &str, at: usize| named::may_press(&split(text), &speeds, at);
    assert_eq!([0, 1].map(|at| may("Slow it down, like ten percent", at)), [false, true]);
    assert!(!may("Give it four stars", 2) && may("Zoom in two times", 3) && may("Open the one with two pages", 4));
    assert!(may("Make this one slow", 0), "here it is no number");
}

#[test]
fn what_is_typed_or_dragged_can_be_meant_but_is_not_pressed() {
    let mixer = page(&[
        "button Mute desktop audio",
        "slider Volume of desktop audio",
        "button Settings",
        "field Search the scenes",
    ]);
    let can = |at: usize| named::can_be_meant(&mixer[at]);
    assert_eq!([0, 1, 2, 3].map(can), [true; 4]);
    for text in ["Turn the desktop sound down a bit.", "Look for a scene."] {
        assert_eq!(meant(text, "Studio", &mixer), None, "{text}");
    }
}

#[test]
fn what_could_be_wrong_or_does_harm_is_left_to_the_ai() {
    for (screen, text) in [
        (MAIL, "What does Anna want?"),
        (MAIL, "Tell Anna that I am coming."),
        (MAIL, "Open the mail from Peter."),
        (MAIL, "Delete it."),
        (MAIL, "Send it."),
        (MAIL, "This is spam."),
        (MAIL, "Don't archive it."),
        (MAIL, "Open the newest mail."),
        (MAIL, "Archive everything from Anna."),
        (MAIL, "Open the mail from Anna and answer it."),
        (MAIL, "Friday is fine for me."),
        (MAIL, "It is late. Open the drafts."),
        (MAIL, "Put the settings away."),
        (VIDEO, "Subscribe to him."),
        (&["button Clips", "button Undo"], "Start over on this clip."),
        (VIDEO, "Save it."),
        (VIDEO, "I dislike it."),
        (VIDEO, "Play the third one."),
        (VIDEO, "Lisbon is lovely."),
        (VIDEO, "Home."),
        (VIDEO, "Thank you."),
    ] {
        assert_eq!(pressed(text, "Helium", &page(screen)), None, "{text}");
    }
}

#[test]
fn what_is_on_already_is_not_turned_off_by_a_press() {
    let captions = page(&["button Turn off captions", "button Raise hand", "button Turn off microphone"]);
    assert_eq!(pressed("Turn on the microphone.", "Meet", &captions), None);
    assert_eq!(pressed("Turn on the captions.", "Meet", &captions), None);
    assert_eq!(pressed("Turn off the captions.", "Meet", &captions).as_deref(), Some("Turn off captions"));
    assert_eq!(pressed("Mute me.", "Meet", &captions).as_deref(), Some("Turn off microphone"));
    let mut bluetooth = page(&["checkbox Bluetooth"]);
    assert_eq!(pressed("Turn on Bluetooth.", "Settings", &bluetooth), None, "nobody knows whether it is on");
    bluetooth[0].value = Some("0".into());
    assert_eq!(pressed("Turn on Bluetooth.", "Settings", &bluetooth).as_deref(), Some("Bluetooth"));
    assert_eq!(pressed("Turn off Bluetooth.", "Settings", &bluetooth), None);
    let words = page(&["checkbox Captions"]);
    let may = |text: &str| named::may_press(&split(text), &words, 0);
    assert!(may("I want the words on the screen"), "here nothing is turned on");
    assert!(!may("Turn the words on") && !may("Captions on") && !may("Switch on the words"));
}

#[test]
fn of_several_with_one_name_none_is_pressed_and_never_what_does_harm() {
    let shop = page(&["link Cart 2 items", "button Add to cart", "button Buy now", "button Filter", "button Filter"]);
    assert_eq!(pressed("Put it in my cart.", "Shop", &shop), None, "two could be it");
    assert_eq!(pressed("Filter it.", "Shop", &shop), None);
    let may = |at: usize| named::may_press(&split("Do it"), &shop, at);
    assert_eq!([0, 1, 2, 3].map(may), [true, true, false, false]);
    // What a mail or an article is called does no harm.
    let news = page(&["link They want to delete all of the old post boxes in town", "button Delete all"]);
    assert_eq!([0, 1].map(|at| named::may_press(&split("Open it"), &news, at)), [true, false]);
}

/// With the model as it is in the engine.
fn meant(text: &str, app: &str, controls: &[Listed]) -> Option<String> {
    let frame = crate::quiet::Rect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 };
    let window =
        Window { app: app.into(), number: 1, title: app.into(), frame, elements: controls.to_vec(), is_partial: false };
    static KEPT: LazyLock<Kept> = LazyLock::new(Kept::default);
    super::super::meant(text, || Some(window), &KEPT).map(|(window, at, _)| window.elements[at].label.clone())
}

#[test]
fn the_small_model_knows_what_is_meant_in_other_words_and_leaves_the_rest() {
    #[rustfmt::skip]
    let docs = page(&[
        "button Undo (⌘Z)", "button Redo (⌘Y)", "button Print (⌘P)", "button Bold (⌘B)", "button Italic (⌘I)", "button Underline (⌘U)",
        "button Text color", "button Insert link (⌘K)", "button Insert image", "button Increase font size", "button Decrease font size",
        "menu File", "menu Edit", "button Share", "button Delete page",
    ]);
    let app = "Letter to the landlord - Google Docs";
    assert_eq!(meant("make the letters fat", app, &docs).as_deref(), Some("Bold (⌘B)"));
    assert_eq!(meant("Make it bold.", app, &docs).as_deref(), Some("Bold (⌘B)"));
    for text in [
        "What does the letter say about the rent?",
        "Write that I will pay on Friday.",
        "Throw this page away.",
        "Give it to my colleagues.",
        "Don't make it bold.",
        "The landlord called again.",
    ] {
        assert_eq!(meant(text, app, &docs), None, "{text}");
    }
}

#[test]
fn a_full_screen_is_read_in_portions_and_says_the_same() {
    let small = Small::read(include_bytes!("../small/model.bin")).unwrap();
    let mut names: Vec<String> = (0..70).map(|at| format!("Row number {at} , row , Mail")).collect();
    names[3] = "Bold (Ctrl+B) , button , Docs".into();
    names[66] = "Italic (Ctrl+I) , button , Docs".into();
    let (all, two) = (
        small.fits("make the letters fat", &names),
        small.fits("make the letters fat", &[names[3].clone(), names[66].clone()]),
    );
    assert_eq!(all.len(), 70);
    assert!(all.iter().all(|sure| *sure <= all[3]) && all[3] > 0.5, "{}", all[3]);
    let (among_all, alone) = ((all[66] / all[3]).ln(), (two[1] / two[0]).ln());
    assert!((among_all - alone).abs() < 0.01, "{among_all} and {alone}");
}

#[test]
fn a_file_that_is_no_model_is_not_taken_for_one() {
    let model = include_bytes!("../small/model.bin");
    assert!(Small::read(b"").is_none() && Small::read(b"EYELINE1").is_none() && Small::read(&model[1..]).is_none());
    assert!(Small::read(&model[..model.len() - 1]).is_none());
    let small = Small::read(model).unwrap();
    assert!(small.fits("make it bold", &[]).is_empty());
    // Letters that it has never seen, and none at all.
    let fits = small.fits("", &["".into(), "ڜ𐍈 Łódź naïve 日本".into(), "x".repeat(5000)]);
    assert!(fits.len() == 3 && fits.iter().all(|fit| (0.0..=1.0).contains(fit)));
}

/// What the program that taught it says for the same words, with whole numbers instead of bytes.
#[test]
#[ignore = "needs what the other program says"]
fn the_small_model_says_the_same_as_where_it_was_made() {
    let told: serde_json::Value =
        serde_json::from_slice(&std::fs::read(std::env::var("SAME").unwrap()).unwrap()).unwrap();
    let small = Small::read(include_bytes!("../small/model.bin")).unwrap();
    for one in told.as_array().unwrap() {
        let list = |name: &str| one[name].as_array().unwrap().clone();
        let names: Vec<String> = list("names").iter().map(|name| name.as_str().unwrap().into()).collect();
        let began = std::time::Instant::now();
        let fits = small.fits(one["text"].as_str().unwrap(), &names);
        let took = began.elapsed().as_millis();
        let most =
            list("sure").iter().zip(&fits).map(|(a, b)| (a.as_f64().unwrap() as f32 - b).abs()).fold(0.0, f32::max);
        println!("{} controls in {took} ms, at most {most:.3} apart", names.len());
        assert!(most < 0.06, "{one}");
    }
}

/// CASES=file cargo test press_cases -- --ignored --nocapture : how often both are right for sentences from a file.
#[test]
#[ignore = "needs a file with sentences"]
fn press_cases() {
    let file = std::env::var("CASES").unwrap();
    let all: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let (mut told, small) = (Vec::new(), Kept::default());
    for one in all.as_array().unwrap() {
        let word = |name: &str| one[name].as_str().unwrap_or_default().to_string();
        let listed = one["controls"].as_array().unwrap();
        let elements: Vec<_> =
            listed.iter().map(|one| control(one["role"].as_str().unwrap(), one["label"].as_str().unwrap())).collect();
        let frame = crate::quiet::Rect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 };
        let window = Window { app: word("app"), number: 1, title: word("app"), frame, elements, is_partial: false };
        let text = word("text");
        let words = fluent(split(&text));
        let label = |at: usize| window.elements[at].label.clone();
        let by_rules = fit(&words, &window.app, &window.elements);
        let began = std::time::Instant::now();
        let all = small.guess(&text, &window).unwrap_or_default();
        let (best, sure) = all.first().copied().unzip();
        let rules_sure = by_rules.and_then(|named| all.iter().find(|one| one.0 == named.at)).map(|one| one.1);
        let took = began.elapsed().as_millis() as u64;
        let may = best.is_some_and(|at| named::may_press(&words, &window.elements, at));
        let (best, is_tried) = (best.map(label), super::super::can_be_press(&text, &words));
        told.push(serde_json::json!({"app": word("app"), "text": text, "want": word("want"), "tried": is_tried, "rules": by_rules.map(|named| label(named.at)),
            "certain": by_rules.is_some_and(|named| named.is_certain),
            "rules_sure": rules_sure, "best": best, "sure": sure, "may": may, "ms": took}));
    }
    std::fs::write(file + ".fit", serde_json::to_string(&told).unwrap()).unwrap();
}

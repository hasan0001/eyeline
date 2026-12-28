//! What the AI has done for some words is done at once the next time. The same as `HabitsTests.swift`.

use super::fakes::{Bar, ms, saying, text, thing};
use crate::habits::{is_same, phrase};
use crate::{Deed, Handled, News, System, Thing, Things};
use parts::{Heard, Thought};
use std::path::PathBuf;

const BILLS: &str = "Open the folder with the invoices";
const BLACK: &str = "Make everything black please";

fn invoices() -> Thing {
    thing(1, "row", "Invoices")
}

fn dark() -> Thing {
    thing(2, "radio", "Dark")
}

fn sort() -> Thing {
    thing(5, "menu", "Sort")
}

fn size() -> Thing {
    thing(7, "menuitem", "Size")
}

fn on(app: &str, elements: Vec<Thing>) -> Option<Things> {
    Some(Things { app: text(app), elements, ..Things::default() })
}

fn desk() -> Option<Things> {
    on("Finder", vec![invoices(), dark(), thing(3, "radio", "Light"), thing(4, "button", "Delete"), sort()])
}

fn clicked(thing: Thing) -> Handled {
    let (role, label) = (Some(thing.role), Some(thing.label));
    Handled { doing: text("click"), app: text("Finder"), role, label, worked: true, ..Handled::default() }
}

fn pressed(key: &str, held: &[&str]) -> Handled {
    let modifiers = held.iter().map(|one| text(one)).collect();
    Handled {
        doing: text("key"),
        app: text("Finder"),
        key: Some(text(key)),
        modifiers,
        worked: true,
        ..Handled::default()
    }
}

fn did(doing: &str) -> Handled {
    Handled { doing: text(doing), app: text("Finder"), worked: true, ..Handled::default() }
}

fn bar() -> Bar {
    bar_with(None)
}

fn bar_with(file: Option<PathBuf>) -> Bar {
    let mut bar = Bar::made(System::Mac, file);
    bar.set().things = desk();
    bar
}

impl Bar {
    /// Said to the AI, which does this and says so.
    fn teach(&mut self, said: &str, used: Vec<Handled>) {
        self.teach_so(said, used, "Clicking", "Done.");
    }

    fn teach_so(&mut self, said: &str, used: Vec<Handled>, doing: &str, reply: &str) {
        self.set().used = used;
        self.said(said);
        self.think([Thought::Doing(text(doing)), saying(reply), Thought::Done]);
        self.rest();
        self.tell(News::Silence);
    }

    /// They talk about something else, so what came before was right.
    fn go_on(&mut self) {
        self.set().used = Vec::new();
        for said in ["How late is it?", "Thanks a lot"] {
            self.said(said);
            self.think([saying("Yes."), Thought::Done]);
            self.tell(News::Silence);
        }
        self.rest();
    }

    /// What was clicked for this, and how often the AI was told something.
    fn say(&mut self, words: &str) -> (Vec<Deed>, usize) {
        let (deeds, told) = (self.outside().did.len(), self.outside().told.len());
        self.set().used = Vec::new();
        self.hear([Heard::Begins]);
        self.pause(words);
        self.said(&format!("{words}."));
        self.rest();
        (self.outside().did[deeds..].to_vec(), self.outside().told.len() - told)
    }

    fn last_told(&self) -> String {
        self.outside().told.last().map_or(String::new(), |(text, _)| text.clone())
    }

    fn has_learnt(&self) -> bool {
        self.talk.state().has_learnt
    }
}

#[test]
fn the_same_words_need_no_ai_when_they_name_the_thing() {
    let mut bar = bar();
    bar.teach(BILLS, vec![clicked(invoices())]);
    assert!(bar.outside().did.is_empty() && bar.outside().told.len() == 1);
    bar.go_on();
    let told = bar.outside().told.len();
    bar.words("Eyeline, open the folder with the invoices");
    assert!(bar.outside().did.is_empty(), "they still speak");
    bar.hear([Heard::Breath(text("Eyeline, open the folder with the invoices"))]);
    assert!(bar.outside().did.is_empty(), "they may only be breathing");
    bar.hear([Heard::Pause(text("Eyeline, open the folder with the invoices"))]);
    assert_eq!(bar.outside().did, [Deed::Click(invoices())]);
    assert_eq!(bar.talk.state().doing, "Clicking Invoices");
    bar.said("Eyeline, open the folder with the invoices, please.");
    assert_eq!(bar.outside().told.len(), told);
    bar.said("What is in there?");
    assert!(bar.last_told().contains("done for me without you: clicked “Invoices”"), "{}", bar.last_told());
}

#[test]
fn other_words_have_to_be_right_twice() {
    let mut bar = bar();
    bar.teach(BLACK, vec![clicked(dark())]);
    bar.go_on();
    assert_eq!(bar.say(BLACK), (vec![], 1));
    bar.set().used = vec![clicked(dark())];
    bar.think([Thought::Doing(text("Clicking")), Thought::Done]);
    bar.rest();
    bar.go_on();
    assert_eq!(bar.say("Can you make everything black?"), (vec![Deed::Click(dark())], 0));
}

#[test]
fn it_is_left_to_the_ai_when_the_thing_is_not_there_once_and_usable() {
    let mut bar = bar();
    bar.teach(BILLS, vec![clicked(invoices())]);
    bar.go_on();
    let grey = Thing { enabled: false, ..invoices() };
    let partial = Things { partial: true, ..desk().unwrap() };
    for (why, things) in [
        ("another app", on("Mail", vec![invoices()])),
        ("two with this label", on("Finder", vec![invoices(), thing(9, "row", "Invoices")])),
        ("a label that has changed", on("Finder", vec![thing(1, "row", "Invoices 2027")])),
        ("another role", on("Finder", vec![thing(1, "tab", "Invoices")])),
        ("greyed out", on("Finder", vec![grey])),
        ("there may be more", Some(partial)),
        ("nobody knows", None),
    ] {
        bar.set().things = things;
        assert_eq!(bar.say(BILLS), (vec![], 1), "{why}");
        assert!(!bar.last_told().contains("did not work"), "{why}: it is told nothing wrong");
        bar.think([saying("Yes."), Thought::Done]);
        bar.tell(News::Silence);
    }
    bar.set().things = desk();
    assert_eq!(bar.say(BILLS).0, [Deed::Click(invoices())]);
}

#[test]
fn a_correction_leaves_nothing() {
    for correction in ["No, not that", "Undo that", "Wrong one", "Stop"] {
        let mut bar = bar();
        bar.teach(BILLS, vec![clicked(invoices())]);
        bar.set().used = Vec::new();
        bar.said(correction);
        bar.think([saying("Sorry."), Thought::Done]);
        bar.tell(News::Silence);
        bar.go_on();
        assert!(!bar.has_learnt(), "{correction}");
    }
}

#[test]
fn a_correction_after_it_was_used_forgets_it() {
    for correction in ["No, not that", "Undo that", "Stop"] {
        let mut bar = bar();
        bar.teach(BILLS, vec![clicked(invoices())]);
        bar.go_on();
        assert!(bar.say(BILLS).0 == [Deed::Click(invoices())] && bar.has_learnt());
        bar.said(correction);
        assert!(!bar.has_learnt(), "{correction}");
    }
}

#[test]
fn a_correction_while_the_ai_still_speaks_counts_too() {
    let mut bar = bar();
    bar.set().used = vec![clicked(invoices())];
    bar.said(BILLS);
    bar.think([Thought::Doing(text("Clicking")), saying("Here are")]);
    // It is still on its way to the AI when the answer ends.
    bar.set().look_takes = ms(60);
    bar.said("No, not that");
    bar.think([Thought::Done]);
    bar.pass(ms(80));
    bar.set().used = Vec::new();
    bar.think([saying("Sorry."), Thought::Done]);
    bar.go_on();
    assert!(!bar.has_learnt());
}

#[test]
fn a_correction_before_the_engine_has_told_what_was_done_counts_too() {
    let mut bar = bar();
    bar.set().used = vec![clicked(invoices())];
    bar.said(BILLS);
    bar.think([Thought::Doing(text("Clicking")), saying("Done."), Thought::Done]);
    bar.tell(News::Heard(Heard::Said(text("No, not that"))));
    bar.rest();
    bar.set().used = Vec::new();
    bar.think([saying("Sorry."), Thought::Done]);
    bar.go_on();
    assert!(!bar.has_learnt());
}

#[test]
fn other_words_for_the_same_thing_are_a_correction_too() {
    let mut bar = bar();
    bar.teach(BILLS, vec![clicked(invoices())]);
    bar.teach("Show me all the pictures", vec![clicked(invoices())]);
    bar.go_on();
    assert!(bar.say(BILLS).0.is_empty());
}

#[test]
fn nothing_is_learnt_from_what_depends_on_the_moment_or_asks_or_is_dangerous() {
    for said in [
        "Open that folder with the invoices",
        "Open the last invoices",
        "Show him the invoices",
        "Open the invoices from today",
        "Open the first invoices",
        "What is in the invoices",
        "Where are the invoices",
        "Is the invoices folder full?",
        "Delete the invoices",
        "Send the invoices",
        "Invoices",
    ] {
        let mut bar = bar();
        for _ in 0..2 {
            bar.teach(said, vec![clicked(invoices())]);
            bar.go_on();
        }
        assert!(!bar.has_learnt(), "{said}");
    }
}

#[test]
fn nothing_is_learnt_from_what_is_more_than_a_click_or_two() {
    let mut bar = bar();
    let click = || clicked(invoices());
    let elsewhere = |app: &str, done: Handled| Handled { app: text(app), ..done };
    for used in [
        vec![],
        vec![clicked(thing(4, "button", "Delete"))],
        vec![clicked(thing(6, "field", "Password"))],
        vec![did("click")],
        vec![did("type")],
        vec![click(), did("type")],
        vec![Handled { worked: false, ..click() }],
        vec![click(), click()],
        vec![click(), clicked(dark()), clicked(sort())],
        vec![click(), elsewhere("Mail", clicked(dark()))],
        vec![elsewhere("1Password", click())],
        vec![elsewhere("Passwörter", click())],
        vec![elsewhere("Schlüsselbundverwaltung", click())],
        vec![pressed("w", &["meta"])],
        vec![pressed("f4", &["alt"])],
        vec![pressed("enter", &[])],
        vec![pressed("a", &[])],
        vec![did("open"), click()],
    ] {
        bar.teach(BILLS, used.clone());
        bar.go_on();
        assert!(!bar.has_learnt(), "{used:?}");
    }
    bar.teach_so(BILLS, vec![click()], "Running a command", "Done.");
    bar.teach_so(BILLS, vec![click()], "Clicking", "Do you mean these?");
    bar.teach_so(BILLS, vec![click()], "Clicking", "Sorry, I could not find it.");
    bar.go_on();
    assert!(!bar.has_learnt());
}

/// The connector, the engine and the eye of the Mac have the same list, each in its own program.
#[test]
fn all_know_the_same_apps_for_passwords() {
    let list = |source: &str, begins: &str| {
        let (_, behind) = source.split_once(begins).unwrap_or_else(|| panic!("{begins}"));
        let lines = behind.split_once("]").unwrap().0.lines().filter(|line| !line.trim_start().starts_with("//"));
        let names: Vec<String> = lines.flat_map(|line| line.split('"').skip(1).step_by(2)).map(String::from).collect();
        assert!(names.len() > 60, "{names:?}");
        names
    };
    let connector = list(include_str!("../../../../src/mcp/tools.rs"), "const VAULTS: &[&str] = &[");
    for (source, begins) in [
        (include_str!("../../../../src/orders/routines.rs"), "const VAULTS: &[&str] = &["),
        (include_str!("../habits.rs"), "const VAULTS: &[&str] = &["),
        (include_str!("../../../../bar/Sources/BarCore/Habits.swift"), "private static let vaults = ["),
    ] {
        assert_eq!(list(source, begins), connector);
    }
}

#[test]
fn what_is_said_into_its_work_teaches_nothing() {
    let mut bar = bar();
    bar.set().used = vec![clicked(invoices())];
    bar.said("Make the sidebar wider");
    bar.think([Thought::Doing(text("Clicking"))]);
    bar.said(BILLS);
    bar.think([Thought::Doing(text("Clicking")), Thought::Done]);
    bar.rest();
    bar.go_on();
    assert!(!bar.has_learnt());
}

#[test]
fn it_waits_when_the_words_can_go_on() {
    let mut bar = bar();
    bar.teach("Show the invoices", vec![clicked(invoices())]);
    bar.teach("Show the invoices in dark", vec![clicked(dark())]);
    bar.go_on();
    bar.pause("Show the invoices");
    assert!(bar.outside().did.is_empty());
    bar.said("Show the invoices.");
    assert_eq!(bar.outside().did, [Deed::Click(invoices())]);
}

#[test]
fn it_is_also_done_at_once_soon_after_another_sentence() {
    let mut bar = bar();
    bar.teach(BILLS, vec![clicked(invoices())]);
    bar.go_on();
    let told = bar.outside().told.len();
    bar.said("What does this mean?");
    bar.hear([Heard::Begins]);
    bar.pause(BILLS);
    assert_eq!(bar.outside().did, [Deed::Click(invoices())]);
    bar.said(BILLS);
    assert_eq!(bar.outside().told_texts()[told..].len(), 2);
    assert!(bar.last_told().starts_with("What does this mean?"), "{}", bar.last_told());
}

#[test]
fn the_ai_does_the_rest_of_a_longer_sentence() {
    let mut bar = bar();
    bar.teach(BILLS, vec![clicked(invoices())]);
    bar.go_on();
    let told = bar.outside().told.len();
    bar.hear([Heard::Pause(text(BILLS))]);
    bar.hear_said(&format!("{BILLS} and count"), &format!("{BILLS} and count them."));
    assert!(bar.outside().did == [Deed::Click(invoices())] && bar.outside().told.len() == told + 1);
    assert!(bar.last_told().contains("Already done of this: clicked “Invoices”"), "{}", bar.last_told());
}

const BIGGEST: &str = "Put the biggest files on the top, by size";

fn with_size() -> Option<Things> {
    on("Finder", desk().unwrap().elements.into_iter().chain([size()]).collect())
}

#[test]
fn a_menu_and_what_is_in_it() {
    let mut bar = bar();
    bar.teach(BIGGEST, vec![clicked(sort()), clicked(size())]);
    bar.go_on();
    bar.pause(BIGGEST);
    assert_eq!(bar.outside().did, [Deed::Click(sort())]);
    // It takes a moment to open.
    bar.pass(ms(200));
    bar.set().things = with_size();
    bar.pass(ms(80));
    assert_eq!(bar.outside().did, [Deed::Click(sort()), Deed::Click(size())]);
    let told = bar.outside().told.len();
    bar.said(BIGGEST);
    assert_eq!(bar.outside().told.len(), told);
    bar.pass(ms(1300));
    assert_eq!(bar.talk.state().doing, "", "it does not stay there");
}

#[test]
fn the_ai_is_told_the_truth_when_the_menu_stays_shut() {
    let mut bar = bar();
    bar.teach(BIGGEST, vec![clicked(sort()), clicked(size())]);
    bar.go_on();
    bar.pause(BIGGEST);
    bar.pass(ms(1700));
    bar.said(BIGGEST);
    let told = bar.last_told();
    assert!(told.contains("Already done of this: clicked “Sort”"), "{told}");
    assert!(told.contains("Clicking Size did not work") && !told.contains("Clicking Sort"), "{told}");
    assert!(!bar.has_learnt());
}

#[test]
fn a_stop_ends_it_between_two_steps() {
    let mut bar = bar();
    bar.teach(BIGGEST, vec![clicked(sort()), clicked(size())]);
    bar.go_on();
    bar.pause(BIGGEST);
    bar.tell(News::Stop);
    bar.set().things = with_size();
    bar.pass(ms(2000));
    assert_eq!(bar.outside().did, [Deed::Click(sort())]);
}

#[test]
fn a_shortcut_is_learnt_too() {
    let (mut bar, said) = (bar(), "Look for something on the page");
    for _ in 0..2 {
        bar.teach_so(said, vec![pressed("f", &["meta"])], "Pressing keys", "Done.");
        bar.go_on();
    }
    assert_eq!(bar.say(said).0, [Deed::Key { key: text("f"), held: vec![text("meta")] }]);
}

#[test]
fn half_a_minute_without_a_correction_is_enough() {
    let mut bar = bar();
    bar.teach(BILLS, vec![clicked(invoices())]);
    bar.pass(ms(29_000));
    assert!(!bar.has_learnt());
    bar.pass(ms(1_500));
    assert!(bar.has_learnt());
}

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let folder = std::env::temp_dir().join(format!("eyeline-habits-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        Folder(folder)
    }

    fn file(&self) -> PathBuf {
        self.0.join("habits.json")
    }

    fn bar(&self) -> Bar {
        bar_with(Some(self.file()))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn it_is_kept_for_the_person_alone_until_they_want_it_forgotten() {
    let folder = Folder::new("kept");
    let mut first = folder.bar();
    first.teach(BILLS, vec![clicked(invoices())]);
    assert!(!folder.file().exists(), "it can still be corrected");
    first.go_on();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(folder.file()).unwrap().permissions().mode() & 0o777, 0o600);
    }
    let kept: serde_json::Value = serde_json::from_slice(&std::fs::read(folder.file()).unwrap()).unwrap();
    // The words, the app, the role and the label, and nothing else of what was said or seen. The Mac's eye reads the same.
    let step = serde_json::json!({"role": "row", "label": "Invoices"});
    let words = ["open", "folder", "with", "invoices"];
    assert_eq!(kept, serde_json::json!([{"words": words, "app": "Finder", "steps": [step], "sure": true}]));

    let mut second = folder.bar();
    assert_eq!(second.say(BILLS).0, [Deed::Click(invoices())]);
    second.tell(News::ForgetHabits);
    assert!(!second.has_learnt() && second.talk.state().reply.contains("forgotten"));
    assert!(!folder.bar().has_learnt());
}

#[test]
fn the_oldest_unused_go_first_and_a_broken_file_does_no_harm() {
    let folder = Folder::new("many");
    let one = |n: usize| {
        let step = serde_json::json!({"role": "row", "label": "Invoices"});
        let words = ["open", "invoices", "of", &n.to_string()].map(String::from);
        serde_json::json!({"words": words, "app": "Finder", "steps": [step], "sure": true})
    };
    let all: Vec<_> = (0..500).map(one).collect();
    std::fs::write(folder.file(), serde_json::to_vec(&all).unwrap()).unwrap();
    let mut bar = folder.bar();
    assert_eq!(bar.say("Open the invoices of 0").0, [Deed::Click(invoices())]);
    bar.go_on();
    bar.teach(BILLS, vec![clicked(invoices())]);
    bar.go_on();
    let kept: Vec<serde_json::Value> = serde_json::from_slice(&std::fs::read(folder.file()).unwrap()).unwrap();
    assert_eq!(kept.len(), 500);
    assert!(kept.contains(&one(0)) && !kept.contains(&one(1)) && kept.contains(&one(2)));

    std::fs::write(folder.file(), b"{ not json").unwrap();
    let mut bar = folder.bar();
    assert!(!bar.has_learnt());
    bar.teach(BILLS, vec![clicked(invoices())]);
    bar.go_on();
    assert!(folder.bar().has_learnt());
}

#[test]
fn the_same_words_are_the_same_without_politeness_and_spelling() {
    let known = phrase(BILLS).unwrap();
    for (said, same) in [
        ("Okay, could you open the folder with invoices for me, please?", true),
        ("Hey Eyeline, just open the folder with the invoices now", true),
        ("Open the pholder with the invoices", true),
        ("Open a folder with the invoices", true),
        ("Open the folder with the invoice", false),
        ("Close the folder with the invoices", false),
        ("Open the folder without the invoices", false),
        ("Open the folders with the invoices", false),
    ] {
        assert_eq!(phrase(said).is_some_and(|said| is_same(&said, &known)), same, "{said}");
    }
}

#[test]
fn a_name_a_number_a_colour_a_month_or_an_opposite_is_never_a_slip() {
    for (one, other) in [
        ("Open the chat with Maria", "Open the chat with Marya"),
        ("Go to page 2", "Go to page 3"),
        ("Go to page two", "Go to page ten"),
        ("Take the grey lamp", "Take the green lamp"),
        ("Go to the week in June", "Go to the week in July"),
        ("Turn the sound on", "Turn the sound off"),
        ("Open the left panel", "Open the right panel"),
        ("Make the light mode", "Make the dark mode"),
    ] {
        let (a, b) = (phrase(one).unwrap(), phrase(other).unwrap());
        assert!(is_same(&a, &a) && !is_same(&a, &b) && !is_same(&b, &a), "{one} / {other}");
    }
}

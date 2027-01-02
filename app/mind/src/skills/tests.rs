use super::*;
use serde_json::json;
use std::{env, process};

struct Place(PathBuf);

impl Place {
    fn new(name: &str) -> Place {
        let folder = env::temp_dir().join(format!("eye-skills-{name}-{}", process::id()));
        let _ = fs::remove_dir_all(&folder);
        Place(folder)
    }

    fn skills(&self) -> Skills {
        Skills::new(&self.0)
    }

    fn files(&self) -> Vec<String> {
        let all = fs::read_dir(self.0.join(FOLDER)).into_iter().flatten().flatten();
        let mut names: Vec<_> = all.map(|file| file.file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn contact(name: &str, phone: &str) -> Vec<Value> {
    let steps = json!([
        {"type": "type", "name": "Name", "text": name, "app": "Contacts"},
        {"type": "type", "name": "Phone", "text": phone, "app": "Contacts"},
        {"type": "click", "name": "Add contact", "app": "Contacts"},
    ]);
    steps.as_array().unwrap().clone()
}

fn act(steps: Vec<Value>) -> Value {
    json!({"actions": steps})
}

fn message(to: &str, words: &str) -> Value {
    act(vec![
        json!({"type": "click", "name": to, "app": "Chat"}),
        json!({"type": "type", "name": format!("Message {to}"), "text": words, "app": "Chat"}),
        json!({"type": "click", "name": "Send", "app": "Chat"}),
    ])
}

#[test]
fn a_job_is_kept_without_what_was_typed_and_comes_back_for_one_that_is_alike() {
    let place = Place::new("kept");
    let mut skills = place.skills();
    assert!(skills.record(
        "Add Lena Moor, 555 0199, to the contacts.",
        &[act(contact("Lena Moor", "555 0199"))],
        "today"
    ));
    assert_eq!(place.files(), ["Add to the contacts.md"]);
    let written = fs::read_to_string(place.0.join("skills/Add to the contacts.md")).unwrap();
    assert!(written.starts_with("# Add {1}, {2}, to the contacts\n"), "{written}");
    assert!(
        written.contains("> in Contacts\n> type \"Name\" {1}\n> type \"Phone\" {2}\n> click \"Add contact\""),
        "{written}"
    );
    assert!(!written.contains("Lena") && !written.contains("0199"), "{written}");
    for alike in
        ["Add Tom Reed 555 0142 to my contacts", "Add two more contacts: Tom Reed 555 0142 and Ida Holm 555 0177."]
    {
        assert!(skills.fitting(alike).is_some_and(|words| words.contains("> click \"Add contact\"")), "{alike}");
    }
    for other in ["Add milk to the shopping list", "Call one of my contacts", "What are contacts?", ""] {
        assert_eq!(skills.fitting(other), None, "{other}");
    }
}

#[test]
fn the_same_job_for_somebody_else_is_the_same_skill() {
    let place = Place::new("same");
    let mut skills = place.skills();
    assert!(skills.record(
        "Tell Kim that the meeting starts at ten.",
        &[message("Kim Lee", "The meeting starts at ten.")],
        "a"
    ));
    let words = skills.fitting("Tell Sam the meeting is in room four").expect("somebody else");
    assert!(words.contains("> click \"Kim Lee\"\n> type \"Message Kim Lee\" {1}"), "{words}");
    assert_eq!(skills.fitting("Tell me a joke"), None);
    assert!(skills.record("Tell Sam that lunch is at one.", &[message("Sam Roy", "Lunch is at one.")], "b"));
    assert_eq!(place.files().len(), 1);
    assert_eq!(skills.all()[0].1.times, 2);
    // In another app it is another job.
    let other =
        act(vec![json!({"type": "open_app", "app": "Mail"}), json!({"type": "click", "name": "New", "app": "Mail"})]);
    assert!(skills.record("Tell Ada that it rains", &[other], "c"));
    assert_eq!(place.files().len(), 2);
}

#[test]
fn what_was_done_for_several_things_is_kept_once() {
    let place = Place::new("each");
    let mut skills = place.skills();
    let steps = [contact("Tom Reed", "555 0142"), contact("Ida Holm", "555 0177")].concat();
    assert!(skills.record("Add two contacts: Tom Reed 555 0142 and Ida Holm 555 0177.", &[act(steps)], "today"));
    let (_, skill) = &skills.all()[0];
    assert_eq!((skill.steps.len(), skill.is_each), (4, true));
    let written = fs::read_to_string(&skills.all()[0].0).unwrap();
    assert!(!written.contains("Ida") && !written.contains("Tom") && !written.contains("555"), "{written}");
    assert!(skills.fitting("Add a contact: Max Lund 555 0123").unwrap().contains(EACH));
    // Clicks alone that look the same are not the same thing done twice.
    let steps = ["One", "One", "One"].map(|name| json!({"type": "click", "name": name, "app": "Game"}));
    assert!(skills.record("Press one three times", &[act(steps.to_vec())], "today"));
    assert!(!skills.all().iter().any(|(_, skill)| skill.said.contains("Press") && skill.is_each));
}

/// They dictate one thing and the AI writes another, so nobody can tell which words of theirs are private.
#[test]
fn of_what_was_typed_in_other_words_nothing_is_kept() {
    let place = Place::new("other-words");
    let mut skills = place.skills();
    assert!(skills.record(
        "Tell Kim politely that my knee hurts again",
        &[message("Kim Lee", "Dear Kim, I am unwell.")],
        "today"
    ));
    let written = fs::read_to_string(&skills.all()[0].0).unwrap();
    for private in ["knee", "hurts", "unwell"] {
        assert!(!written.contains(private), "{written}");
    }
}

#[test]
fn what_cannot_be_done_again_is_not_kept() {
    let place = Place::new("not-kept");
    let mut skills = place.skills();
    let click = |more: Value| {
        let mut step = json!({"type": "click", "app": "Mail"});
        step.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        step
    };
    let named = click(json!({"name": "Inbox"}));
    for (why, act) in [
        ("a place", act(vec![named.clone(), click(json!({"x": 4, "y": 5}))])),
        ("no name", act(vec![named.clone(), click(json!({"element": 4}))])),
        ("one step", act(vec![named.clone()])),
        ("a secret", act(vec![named.clone(), json!({"type": "type", "name": "Password", "text": "a", "app": "Mail"})])),
        ("a script", json!({"script": "click('a')", "actions": []})),
    ] {
        assert!(!skills.record("Do the thing in Mail", &[act], "today"), "{why}");
    }
    let two = act(vec![named.clone(), click(json!({"name": "Archive"}))]);
    assert!(!skills.record("Is there mail?", std::slice::from_ref(&two), "today"));
    assert!(!skills.record("Show account 4000 1234 5678 9010", &[two], "today"));
    assert!(place.files().is_empty());
}

#[test]
fn what_was_wrong_is_forgotten_and_what_was_there_before_comes_back() {
    let place = Place::new("wrong");
    let mut skills = place.skills();
    let job = |button: &str| {
        act(["Orders", button].map(|name| json!({"type": "click", "name": name, "app": "Shop"})).to_vec())
    };
    skills.record("Show the open orders", &[job("Closed")], "today");
    skills.was_wrong();
    assert!(place.files().is_empty());
    skills.record("Show the open orders", &[job("Open")], "today");
    skills.was_right();
    skills.record("Show the open orders", &[job("Closed")], "today");
    skills.was_wrong();
    assert!(skills.fitting("Show the open orders").unwrap().contains("> click \"Open\""));
}

/// The person can write in them, and a name that they have given stays.
#[test]
fn a_file_that_somebody_has_changed_is_taken_as_it_is() {
    let place = Place::new("changed");
    let mut skills = place.skills();
    let job = act(["Orders", "Open"].map(|name| json!({"type": "click", "name": name, "app": "Shop"})).to_vec());
    skills.record("Show the open orders", std::slice::from_ref(&job), "today");
    let file = skills.all()[0].0.clone();
    fs::write(&file, fs::read_to_string(&file).unwrap().replace("# Show the open orders", "# Morning check")).unwrap();
    assert!(skills.fitting("Do the morning check").is_some());
    skills.record("Show the open orders", &[job], "today");
    assert_eq!(skills.names(), ["Morning check"]);
    fs::write(&file, "").unwrap();
    assert!(skills.names().is_empty());
}

#[test]
fn another_number_is_the_same_job() {
    let place = Place::new("number");
    let mut skills = place.skills();
    let job = |some: &str, other: &str| {
        act([some, "Approve", other, "Hold"]
            .map(|name| json!({"type": "click", "name": name, "app": "Orders"}))
            .to_vec())
    };
    assert!(skills.record(
        "In Orders, approve order one and put order two on hold.",
        &[job("Order 1", "Order 2")],
        "a"
    ));
    assert!(skills.fitting("In Orders, approve order five and put order four on hold.").is_some());
    assert!(skills.record(
        "In Orders, approve order five and put order four on hold.",
        &[job("Order 5", "Order 4")],
        "b"
    ));
    assert_eq!(place.files().len(), 1);
    assert_eq!(skills.all()[0].1.times, 2);
}

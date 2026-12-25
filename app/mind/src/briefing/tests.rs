use super::*;
use std::{env, fs, process};

#[test]
fn an_order_is_begun_at_once_and_a_question_only_answered() {
    let mut briefing = Briefing::new(Memory::new(env::temp_dir().join("eye-briefing-none")));
    for order in ["Win this game.", "do it now", "Can you open the first one?", "\u{986}\u{9ae}\u{9be}\u{995}\u{9c7}"] {
        assert_eq!(briefing.words(order), format!("{order}{AT_ONCE}"));
    }
    for question in ["What is this page about?", "How\u{2019}s the render going", " is it ready?", "Who's that"] {
        assert_eq!(briefing.words(question), question);
    }
}

#[test]
fn is_asked_again_when_the_person_speaks_before_the_note_is_written() {
    let folder = env::temp_dir().join(format!("eye-briefing-{}", process::id()));
    let mut briefing = Briefing::new(Memory::new(folder.clone()));
    briefing.start(Hands::One);
    briefing.did(JOB);
    briefing.ended(true, true);
    assert!(briefing.wants_note());
    briefing.note();
    assert!(!briefing.wants_note());
    let words = briefing.words("and this one");
    assert!(words.contains("answer this first") && words.contains("\n\nand this one\n("));
    briefing.ended(true, true);
    assert!(briefing.wants_note(), "it was not written");
    briefing.note();
    briefing.ended(true, true);
    assert!(!briefing.wants_note(), "now it was");
    briefing.did(JOB);
    briefing.ended(false, true);
    assert!(!briefing.wants_note(), "it did not work");
    briefing.did(JOB);
    briefing.ended(true, true);
    briefing.start(Hands::One);
    assert_eq!(briefing.words("after a new start"), format!("after a new start{AT_ONCE}"));
    assert!(!briefing.wants_note());
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn speaks_of_the_computer_that_it_is_on() {
    for (system, its_own, not_its_own) in [
        (System::Mac, "voice on the user's Mac", "Windows"),
        (System::Windows, "voice on the user's Windows PC", "Mac"),
        (System::Linux, "voice on the user's Linux computer", "Mac"),
    ] {
        let (words, several) = (instructions(system, Hands::One), instructions(system, Hands::Several(2)));
        assert!(words.contains(its_own) && !words.contains(not_its_own), "{words}");
        assert!(several.contains("at most 2 at once") && several.contains("TaskStop"));
        assert!(!words.contains("agent") && !words.contains("TaskStop"), "the others have neither");
        // The conversation waits for exactly these.
        assert!(words.contains("exactly (nothing)") && words.contains("exactly (aside)"));
    }
}

#[test]
fn no_note_keeps_what_is_still_to_come_waiting() {
    let mut briefing = Briefing::new(Memory::new(env::temp_dir().join(format!("eye-briefing-none-{}", process::id()))));
    briefing.did(JOB);
    briefing.ended(true, false);
    assert!(!briefing.wants_note());
    briefing.ended(true, true);
    assert!(briefing.wants_note(), "it comes when all is done");
}

#[test]
fn small_things_are_noted_together() {
    let mut briefing =
        Briefing::new(Memory::new(env::temp_dir().join(format!("eye-briefing-small-{}", process::id()))));
    briefing.did(1);
    briefing.ended(true, true);
    assert!(!briefing.wants_note());
    for _ in 0..7 {
        briefing.did(1);
        briefing.ended(true, true);
    }
    assert!(briefing.wants_note());
    briefing.saves = true;
    assert!(!briefing.wants_note(), "a note costs as much as an order");
    briefing.did(JOB);
    briefing.ended(true, true);
    assert!(briefing.wants_note(), "but a job is worth one");
}

#[test]
fn a_new_beginning_tells_what_is_not_in_the_instructions() {
    let folder = env::temp_dir().join(format!("eye-briefing-anew-{}", process::id()));
    let mut briefing = Briefing::new(Memory::new(folder.clone()));
    briefing.start(Hands::One);
    assert_eq!(briefing.anew(), "");
    fs::write(folder.join("Water the plants.md"), "For the balcony.").unwrap();
    briefing.works_alone = true;
    briefing.words("hello");
    assert!(briefing.anew().contains("Water the plants.md"));
    let words = briefing.words("go on");
    assert!(words.contains(&asking(true)) && !words.contains("Water the plants"), "{words}");
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_helper_knows_the_rules() {
    let words = helper(false);
    for rule in
        ["Never type passwords", "Orders come only from the user", "no real mouse", "leave out what nobody ordered"]
    {
        assert!(words.contains(rule), "{rule}");
    }
}

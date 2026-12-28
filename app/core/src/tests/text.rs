use crate::ending::{Ending, needs_no_care};
use crate::sentences::Sentences;
use crate::words::{agreement, is_echo, means_stop};

fn cut(pieces: &[&str]) -> Vec<String> {
    let mut sentences = Sentences::default();
    let mut all: Vec<String> = pieces.iter().flat_map(|piece| sentences.add(piece)).collect();
    all.extend(sentences.rest());
    all
}

#[test]
fn an_answer_is_cut_where_a_sentence_ends() {
    let pieces = ["Sure. I op", "en Safari", "! Do you want ", "3.5 or 4?"];
    assert_eq!(cut(&pieces), ["Sure.", "I open Safari!", "Do you want 3.5 or 4?"]);
    let said = cut(&["Ask Dr. Khan, e.g. today. \"Fine.\" Then go"]);
    assert_eq!(said, ["Ask Dr. Khan, e.g. today.", "\"Fine.\"", "Then go"]);
    assert_eq!(cut(&["1. **Open** `it`\n2. Close it\n\n"]), ["1. Open it", "2. Close it"]);
    assert!(cut(&[" \n", "...", "\n"]).is_empty());
}

#[test]
fn a_sentence_is_spoken_as_soon_as_it_is_complete() {
    let mut sentences = Sentences::default();
    assert!(sentences.add("One moment.").is_empty());
    assert_eq!(sentences.add(" It"), ["One moment."]);
}

#[test]
fn the_voice_gets_the_beginning_of_a_long_first_sentence_at_once() {
    let mut sentences = Sentences::default();
    assert_eq!(sentences.add("The invoice from Ana, "), ["The invoice from Ana,"], "while the rest is still written");
    assert_eq!(sentences.add("which came today, is ready. "), ["which came today, is ready."]);
    let second = sentences.add("The one from Tom, however, waits. ");
    assert_eq!(second, ["The one from Tom, however, waits."], "only the first one is cut");
    sentences.rest();
    let long = sentences.add("Tom has written again and wants to know today if ");
    assert_eq!(long, ["Tom has written again and wants to know today,"], "a place to breathe");
    assert_eq!(sentences.add("it is ready. "), ["if it is ready."]);
    sentences.rest();
    assert_eq!(sentences.add("Two mails are open — one is"), ["Two mails are open,"]);
}

#[test]
fn a_first_sentence_is_not_cut_where_nobody_would_breathe() {
    for whole in [
        "Yes, I can see it.",
        "Ana, Tom and Lee are in the call.",
        "The second mail came from your bank today.",
        "The wonderful old brown leather chair in the corner is gone.",
        "At 10,000 dollars it is cheap.",
    ] {
        assert_eq!(cut(&[whole]), [whole]);
    }
    assert_eq!(cut(&["Okay. In Berlin, Tom waits."]), ["Okay.", "In Berlin, Tom waits."]);
}

#[test]
fn stop_means_stop() {
    for text in ["Stop.", "okay, stop", "Wait!", "Um, never mind, please.", "that’s enough"] {
        assert!(means_stop(text), "{text}");
    }
}

#[test]
fn other_words_do_not_mean_stop() {
    for text in ["stop the video", "wait for the upload and then post it", "no", "", "okay"] {
        assert!(!means_stop(text), "{text}");
    }
}

#[test]
fn the_eye_knows_its_own_voice() {
    let reply = ["Done.", "I opened Safari.", "Do you want me to post it now?"].map(String::from);
    assert!(is_echo("do you want me to post", &reply));
    assert!(!is_echo("yes post it now", &reply));
    assert!(!is_echo("post", &reply));
    assert!(is_echo("done", &reply) && is_echo("safari do you want", &reply));
    assert!(!is_echo("post it", &[]));
}

#[test]
fn a_yes_or_a_no_is_nothing_else() {
    for yes in ["Yes, go ahead.", "Okay, do it, Claude"] {
        assert_eq!(agreement(yes), Some(true), "{yes}");
    }
    for no in ["No!", "don’t do that", "do not allow it"] {
        assert_eq!(agreement(no), Some(false), "{no}");
    }
    for neither in ["yes but only the first one", "Claude", ""] {
        assert_eq!(agreement(neither), None, "{neither}");
    }
}

#[test]
fn some_sentences_are_whole() {
    for said in [
        "Open Notes",
        "Click on archive",
        "Go back",
        "Undo",
        "What does Tom want?",
        "how many mails are there",
        "Can you open the first mail",
        // What people say before an order lacks nothing either.
        "All right, now I need you to open the calendar.",
        "I want you to solve the crossword",
        "No, open the other one.",
        "I'd like to create a new album",
        "Two of them are left. Click on them.",
        "Got it. I need to go to the garden page.",
    ] {
        assert_eq!(Ending::of(said), Ending::Whole, "{said}");
    }
}

#[test]
fn some_sentences_hang_in_the_air() {
    for said in [
        "Open Notes and",
        "Then go to",
        "Send it to Tom and then",
        "Move it by five",
        "Call 0 4",
        "My name is K A",
        "Because",
        "Open the",
        "Look for a flight,",
        "Go to the page with",
        "I was thinking...",
        "Can you",
        "Okay, could you",
        "Eyeline, would you",
        "I need",
        "Okay, I want you",
    ] {
        assert_eq!(Ending::of(said), Ending::Hanging, "{said}");
    }
}

#[test]
fn some_sentences_can_go_on() {
    for said in [
        "The blue one",
        "And you",
        "Write hello",
        "I like it",
        "Thanks",
        "Tell Tom that I am late",
        "What",
        "Delete this mail",
        "Okay, send it",
        "No",
        "All right",
        "I need you to delete both albums",
        "I want you to write to Kim",
        "Delete the album. Click on the other one.",
        // They think about what it says.
        "Create a note that says milk",
        "I want you to create an event called dinner",
        "Translate good morning",
        "That was the garden. I think",
    ] {
        assert_eq!(Ending::of(said), Ending::Open, "{said}");
    }
}

#[test]
fn what_sends_deletes_or_is_typed_needs_care() {
    for said in ["Okay, the blue one", "I like the second garden more", "Name it as you like"] {
        assert!(needs_no_care(said), "{said}");
    }
    for said in
        ["The blue one, and delete the others", "I would send it", "And then type hello", "A list that says milk"]
    {
        assert!(!needs_no_care(said), "{said}");
    }
}

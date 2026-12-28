//! What counts as an order, and what is said about a plan that is nearly full.

use super::fakes::*;
use crate::{Known, Mode, News};
use parts::{Account, Heard, Saving, Thought, Window};
use std::time::{SystemTime, UNIX_EPOCH};

fn today(bar: &Bar) -> &str {
    bar.talk.state().usage.iter().find(|line| line.starts_with("Today")).unwrap()
}

#[test]
fn an_order_is_a_sentence_that_somebody_has_finished() {
    let mut bar = Bar::new();
    bar.said("What is this?");
    bar.think([saying("The sea. "), Thought::Doing("Clicking".into()), saying("Done."), Thought::Done]);
    // A note of its own, which nobody has ordered.
    bar.think([Thought::Doing("Making a note".into()), saying("(nothing)"), Thought::Done]);
    bar.tell(News::Silence);
    assert_eq!(today(&bar), "Today: 1 order");
    // Two parts that were one sentence.
    bar.said("Write to Kim.");
    bar.pass(ms(500));
    bar.hear([Heard::Words(text("that I am late")), Heard::Said(text("That I am late."))]);
    bar.rest();
    assert_eq!(bar.outside().interrupts, 1);
    bar.think([saying("Writing. "), Thought::Done]);
    bar.tell(News::Silence);
    // Somebody else.
    bar.said("He never came back.");
    bar.think([saying("(nothing)"), Thought::Done]);
    assert_eq!(today(&bar), "Today: 2 orders");
}

#[test]
fn what_is_done_without_the_ai_is_told_apart() {
    let mut bar = Bar::new();
    bar.set().things = in_front([thing(1, "button", "Archive")]);
    bar.pause("Click archive");
    bar.said("Click archive.");
    bar.pass(ms(1000));
    assert_eq!(bar.outside().told, []);
    assert_eq!(today(&bar), "Today: 1 order, 1 of them without Claude");
}

#[test]
fn what_the_engine_knows_is_done_without_the_ai_too() {
    let mut bar = Bar::new();
    bar.set().knows = |_, _| Known { steps: vec![serde_json::json!({"type": "open"})], ..Known::default() };
    bar.said("Show me the Ads of May.");
    assert_eq!((today(&bar), bar.outside().did.len()), ("Today: 1 order, 1 of them without Claude", 1));
}

/// It had been asked early, and the sentence was over before it got it.
#[test]
fn an_order_that_was_on_its_way_counts_once() {
    let mut bar = Bar::new();
    bar.set().can_hold = true;
    bar.set().look_takes = ms(60);
    bar.pause("What is this");
    bar.said("What is this?");
    bar.pass(ms(80));
    bar.think([saying("The sea. "), Thought::Done]);
    assert_eq!((today(&bar), bar.outside().told.len()), ("Today: 1 order", 1));
}

#[test]
fn says_in_a_quiet_moment_how_full_the_plan_is_and_saves_unless_forbidden() {
    let mut bar = Bar::new();
    bar.tell(News::Saving(Some(Saving::Automatic)));
    let in_an_hour = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() + 3600;
    bar.said("What is this?");
    let plan = vec![Window { hours: 5, used: 92.0, until: Some(in_an_hour) }];
    bar.think([Thought::Plan(plan), saying("The sea. "), Thought::Done]);
    assert_eq!(bar.outside().said, ["The sea."], "not into an answer");
    bar.tell(News::Silence);
    bar.rest();
    let said = bar.outside().said[1].clone();
    assert!(
        said.starts_with("Your Claude plan is 92 percent used") && said.ends_with("saving usage already."),
        "{said}"
    );
    assert!(bar.outside().saves);
    bar.tell(News::Saving(Some(Saving::Never)));
    assert!(!bar.outside().saves);
    bar.tell(News::Saving(Some(Saving::Automatic)));
    assert!(bar.outside().saves);
    bar.tell(News::Saving(None));
    assert!(!bar.outside().saves, "there is no small model");
}

fn pro() -> Thought {
    Thought::Account(Some(Account { name: text("Claude Pro"), is_small: true }))
}

/// With a small plan. It has said so.
fn small() -> Bar {
    let mut bar = Bar::new();
    bar.tell(News::Saving(Some(Saving::Automatic)));
    bar.think([pro()]);
    bar.tell(News::Silence);
    bar
}

/// Somebody says it, and the AI finds that it was not meant for it, if it gets it. Whether it got it.
fn chat(bar: &mut Bar, said: &str) -> bool {
    let before = bar.outside().told.len();
    bar.hear_said(said, said);
    let is_told = bar.outside().told.len() > before;
    if is_told {
        bar.think([saying("(nothing)"), Thought::Done]);
    }
    is_told
}

/// The person says this, and it answers.
fn talk(bar: &mut Bar, said: &str, answer: &str) {
    let before = bar.outside().told.len();
    bar.said(said);
    assert_eq!(bar.outside().told.len(), before + 1, "{said}");
    bar.think([saying(answer), Thought::Done]);
    bar.tell(News::Silence);
}

const FILM: [&str; 10] = [
    "He never came back.",
    "What did you eat yesterday?",
    "The rain was so loud that night.",
    "Nobody believed her.",
    "And then she left.",
    "It was a long way home.",
    "You look tired.",
    "I like it here.",
    "She never called again.",
    "We had a boat once.",
];

/// With a small plan, and a film has been on for a while.
fn beside_a_film() -> Bar {
    let mut bar = small();
    let told = FILM.map(|said| chat(&mut bar, said));
    assert_eq!(told, std::array::from_fn(|at| at < 4), "it costs a few sentences and no more");
    bar
}

/// What was said while it started waits until its program has told what the person pays for.
#[test]
fn a_small_plan_makes_the_small_model_talk_from_the_first_sentence_on() {
    let mut bar = Bar::new();
    bar.tell(News::Saving(Some(Saving::Automatic)));
    bar.think([Thought::Failed(text("No connection."))]);
    bar.said("What is this?");
    bar.rest();
    assert!(!bar.outside().saves && bar.outside().told.is_empty());
    bar.think([pro()]);
    assert!(bar.outside().saves && bar.outside().told.is_empty());
    bar.think([Thought::Ready]);
    assert_eq!(bar.outside().told_texts(), ["What is this?"]);
    assert!(bar.outside().said.is_empty(), "the answer comes first");
    bar.think([saying("The sea. "), Thought::Done]);
    bar.tell(News::Silence);
    let said = bar.outside().said[1].clone();
    assert!(said.starts_with("Claude Pro is a small plan, so I use a small model"), "{said}");
    bar.tell(News::Silence);
    bar.think([pro()]);
    assert_eq!(bar.outside().said.len(), 2, "once");
}

/// The real Codex often says it only after it is there.
#[test]
fn the_first_sentence_of_all_waits_a_moment_for_the_account() {
    for (comes_after, saves) in [(700, true), (5_000, false)] {
        let mut bar = Bar::new();
        bar.tell(News::Saving(Some(Saving::Automatic)));
        bar.think([Thought::Ready]);
        bar.said("What is this?");
        bar.pass(ms(comes_after.min(1_900)));
        assert!(bar.outside().told.is_empty());
        if saves {
            bar.think([pro()]);
        }
        bar.pass(ms(200));
        assert_eq!((bar.outside().told.len(), bar.outside().saves), (1, saves), "and not for ever");
        bar.think([saying("The sea. "), Thought::Done, Thought::Account(None), Thought::Ready]);
        bar.tell(News::Silence);
        bar.said("And below?");
        assert_eq!(bar.outside().told.len(), 2, "whoever has no plan waits only once");
    }
}

#[test]
fn half_a_sentence_goes_to_nobody_while_it_saves() {
    let mut bar = small();
    // The minds say so while they save.
    bar.set().can_hold = false;
    bar.pause("What is this");
    bar.pause("What is this thing");
    assert!(bar.outside().told.is_empty());
    bar.said("What is this thing here?");
    assert_eq!(bar.outside().told_texts(), ["What is this thing here?"]);
}

/// The AI has worked for minutes, and nothing else was said meanwhile.
#[test]
fn an_order_is_not_doubted_for_a_second_thought_before_it() {
    let mut bar = small();
    bar.said("Play the game.");
    bar.think([Thought::Doing(text("Clicking"))]);
    bar.pass(ms(90_000));
    for (said, is_doubted) in [("Actually, open my mail.", false), ("Actually, she never came back.", true)] {
        bar.said(said);
        let told = bar.outside().told.last().unwrap().0.clone();
        assert_eq!(
            (told.starts_with(said), told.contains("does not sound like an order")),
            (true, is_doubted),
            "{told}"
        );
        bar.think([Thought::Doing(text("Clicking"))]);
        bar.pass(ms(90_000));
    }
}

#[test]
fn a_film_costs_a_few_sentences_and_no_more() {
    let mut bar = beside_a_film();
    assert!(bar.talk.state().is_unsure, "they can say its name");
    assert_eq!(bar.outside().learned.len(), 4, "it learns nothing about a voice from what nobody has judged");
    // What sounds like an order still gets through, but not for ever.
    let orders = [
        "Open the door!",
        "Send him away.",
        "Tell me the truth.",
        "Look at this.",
        "Show me your hand.",
        "Close it.",
        "Open the letter.",
        "Read this.",
    ];
    assert_eq!(orders.map(|said| chat(&mut bar, said)), std::array::from_fn(|at| at < 6));
    // Whoever means it says the name, and from then on nobody needs it.
    talk(&mut bar, "Eyeline, what time is it?", "Ten past nine. ");
    talk(&mut bar, "The one from the left.", "A boat. ");
    talk(&mut bar, "And the weather tomorrow?", "Rain. ");
}

/// However long they have said nothing, and whatever they say.
#[test]
fn whoever_comes_back_is_heard() {
    let mut bar = small();
    talk(&mut bar, "What is this?", "The sea. ");
    bar.pass(ms(300_000));
    talk(&mut bar, "The one from the left.", "A boat. ");
}

#[test]
fn whoever_says_it_once_more_means_it() {
    let mut bar = beside_a_film();
    assert!(!chat(&mut bar, "What time is it?"));
    assert!(!chat(&mut bar, "He never came back."), "that is another one");
    assert!(!chat(&mut bar, "What time is it?"));
    talk(&mut bar, "what time is it", "Ten past nine. ");
}

#[test]
fn thanks_need_no_answer() {
    let mut bar = small();
    talk(&mut bar, "What time is it?", "Ten past nine. ");
    for said in ["Thank you.", "Okay, great.", "Nice!"] {
        bar.said(said);
    }
    assert_eq!(
        (bar.outside().told.len(), bar.talk.state().is_unsure, bar.talk.state().mode),
        (1, false, Mode::Listening)
    );
    // But to a question they are an answer.
    talk(&mut bar, "Write to Sam.", "Shall I say that we are late? He is there already.");
    talk(&mut bar, "Okay, good.", "Sent. ");
    bar.said("Open the calendar.");
    bar.think([Thought::Doing(text("Clicking"))]);
    bar.said("Perfect.");
    assert_eq!(bar.outside().told.len(), 4, "the AI would begin anew");
    // And with a large plan the AI hears all of it.
    bar.think([saying("Done. "), Thought::Done]);
    bar.tell(News::Silence);
    bar.tell(News::Saving(Some(Saving::Never)));
    bar.said("Thank you.");
    assert_eq!(bar.outside().told.len(), 5);
}

/// Somebody talks with it, and says something now and then that needs no answer.
#[test]
fn whoever_gets_answers_is_heard_on() {
    let mut bar = small();
    for _ in 0..8 {
        assert!(chat(&mut bar, "The rain was so loud that night."));
        talk(&mut bar, "What time is it?", "Ten past nine. ");
    }
}

/// An answer in words takes back one, and an order all of them.
#[test]
fn an_order_opens_it_more_than_an_answer() {
    for (thought, more) in [(saying("Yes. "), 1), (Thought::Doing(text("Clicking")), 4)] {
        let mut bar = beside_a_film();
        bar.said("Open the calendar.");
        bar.think([thought, Thought::Done]);
        bar.tell(News::Silence);
        let told = FILM.iter().filter(|said| chat(&mut bar, said)).count();
        assert_eq!(told, more);
    }
}

const NOTE: &str = "Perhaps it was said to a friend";

#[test]
fn the_ai_hears_that_it_was_perhaps_not_for_it() {
    let mut bar = small();
    let has_note = |bar: &Bar| bar.outside().told_texts().last().is_some_and(|told| told.contains(NOTE));
    for (said, is_perhaps) in [
        ("The one from the left.", true),
        ("Open the calendar.", false),
        ("The one from the left.", true),
        ("What does this say?", false),
        ("Why is it so slow?", true),
        ("Eyeline, the one from the left.", false),
        // Whoever has just talked to it goes on.
        ("Why is it so slow?", false),
    ] {
        talk(&mut bar, said, "Yes. ");
        assert_eq!(has_note(&bar), is_perhaps, "{said}");
    }
    assert!(bar.outside().told[0].0.ends_with("is (nothing).)"), "behind everything else");
    // It took it for that, and was wrong.
    bar.pass(ms(61_000));
    chat(&mut bar, "Why is it so slow?");
    assert!(bar.talk.state().is_unsure, "they can say its name");
    talk(&mut bar, "Why is it so slow?", "Which one do you mean? ");
    assert!(!has_note(&bar), "whoever says it once more means it");
    talk(&mut bar, "The one from the left.", "It is loading. ");
    assert!(!has_note(&bar), "it has asked");
}

/// They have stopped it while it only thought. That does not say that the order was for somebody else.
#[test]
fn whoever_stops_an_order_is_no_film() {
    let mut bar = small();
    for order in ["Open the letter.", "Close the window.", "Look up the train.", "Write to Kim."] {
        bar.hear_said(order, order);
        bar.hear_said("Stop", "Stop.");
        assert!(!bar.talk.state().is_unsure, "{order}");
    }
    let told = bar.outside().told.len();
    bar.hear_said("Hello", "Hello?");
    assert_eq!((bar.outside().said.last(), bar.outside().told.len()), (Some(&text("I'm here.")), told));
    bar.tell(News::Silence);
    assert!(chat(&mut bar, "He never came back."));
    assert!(chat(&mut bar, "What did you eat yesterday?"), "it still hears more than orders");
}

#[test]
fn after_an_order_nobody_is_doubted_for_a_minute() {
    let mut bar = small();
    let has_note = |bar: &Bar| bar.outside().told_texts().last().is_some_and(|told| told.contains(NOTE));
    bar.said("Render the film.");
    bar.think([Thought::Doing(text("Clicking"))]);
    bar.pass(ms(90_000));
    bar.think([saying("Done. "), Thought::Done]);
    bar.tell(News::Silence);
    bar.pass(ms(59_000));
    talk(&mut bar, "The one from the left.", "A boat. ");
    assert!(!has_note(&bar), "it has worked for long");
    // An answer alone does not make it longer: the small models answer films too.
    bar.pass(ms(2_000));
    talk(&mut bar, "The one from the left.", "Which one do you mean?");
    assert!(has_note(&bar));
    talk(&mut bar, "It was a long way home.", "Yes. ");
    assert!(has_note(&bar), "a film does not answer");
}

/// They may say something about its work, also when a film is on. Here it goes on with something from the background.
#[test]
fn while_it_works_it_is_asked_about_more() {
    let mut bar = beside_a_film();
    assert!(!chat(&mut bar, "Rather the red one."));
    bar.think([Thought::Doing(text("Clicking"))]);
    bar.said("Rather the other one.");
    assert!(bar.outside().told_texts()[4].contains(NOTE), "{:?}", bar.outside().told);
}

#[test]
fn a_large_plan_needs_no_note() {
    let mut bar = Bar::new();
    assert!(chat(&mut bar, "The one from the left."));
    assert_eq!(bar.outside().told_texts(), ["The one from the left."]);
    assert!(!bar.talk.state().is_unsure, "it hears everything, so nobody has to say a name");
}

/// In a call its name opens it for one sentence, which needs none.
#[test]
fn what_follows_its_name_in_a_call_is_not_doubted() {
    let mut bar = beside_a_film();
    bar.tell(News::OthersListen(true));
    bar.said("Eyeline?");
    bar.tell(News::Silence);
    bar.said("The one from the left.");
    assert_eq!(bar.outside().told_texts().last(), Some(&"The one from the left."));
}

/// Only an answer to a sentence shows that somebody talks to it.
#[test]
fn what_ends_in_the_background_opens_nothing() {
    let mut bar = beside_a_film();
    bar.think([saying("The render is ready. "), Thought::Done]);
    bar.tell(News::Silence);
    assert!(!chat(&mut bar, "Nobody believed her."));
}

#[test]
fn what_needs_no_ai_is_done_at_any_time() {
    let mut bar = beside_a_film();
    bar.said("Next tab.");
    assert_eq!((bar.outside().did.len(), bar.outside().told.len()), (1, 4));
}

/// The hands have opened it, so the rest of the sentence is for Eyeline too.
#[test]
fn what_the_hands_have_begun_is_finished_by_the_ai() {
    let mut bar = beside_a_film();
    for said in ["Open the door!", "Send him away.", "Tell me the truth.", "Look at this.", "Close it.", "Read this."] {
        assert!(chat(&mut bar, said), "{said}");
    }
    assert!(!chat(&mut bar, "Open the letter."));
    bar.said("Open Notes and write hello.");
    assert_eq!((bar.outside().did.len(), bar.outside().told.len()), (1, 11));
}

#[test]
fn what_they_type_is_for_it_and_so_is_everything_with_a_large_plan() {
    let mut bar = beside_a_film();
    bar.tell(News::Send(text("he never came back")));
    bar.rest();
    assert_eq!(bar.outside().told.len(), 5);
    bar.think([saying("(nothing)"), Thought::Done]);
    assert!(!chat(&mut bar, "Nobody believed her."));
    bar.tell(News::Saving(Some(Saving::Never)));
    assert!(chat(&mut bar, "He never came back.") && chat(&mut bar, "And then she left."), "the AI knows better");
}

#[test]
fn after_a_while_the_film_is_over() {
    let mut bar = beside_a_film();
    bar.pass(ms(599_000));
    assert!(!chat(&mut bar, "What time is it?"));
    bar.pass(ms(601_000));
    talk(&mut bar, "The one from the left.", "A boat. ");
}

/// Whoever switches it on is about to say something to it.
#[test]
fn the_microphone_opens_it_again_and_so_does_a_new_start() {
    let mut bar = beside_a_film();
    bar.tell(News::ToggleMicrophone);
    bar.tell(News::ToggleMicrophone);
    talk(&mut bar, "What time is it?", "Ten past nine. ");
    let mut bar = beside_a_film();
    bar.think([Thought::Failed(text("No connection."))]);
    bar.tell(News::Retry);
    bar.think([Thought::Ready]);
    talk(&mut bar, "What time is it?", "Ten past nine. ");
}

/// Each part goes out again with the ones before, and is one sentence all the same.
#[test]
fn whoever_pauses_often_is_no_film() {
    let mut bar = small();
    assert!(chat(&mut bar, "He never came back.") && chat(&mut bar, "Nobody believed her."));
    for (first, part) in [("the one", "The one."), ("with", "With the boat."), ("from", "From the left side.")] {
        bar.hear_said(first, part);
        bar.pass(ms(500));
    }
    let whole = "The one, with the boat, from the left side.";
    assert!(bar.outside().told_texts().last().is_some_and(|told| told.starts_with(whole)), "{:?}", bar.outside().told);
    bar.think([saying("A boat. "), Thought::Done]);
    bar.tell(News::Silence);
    assert!(chat(&mut bar, "It was a long way home."), "it was one sentence, and it has answered that");
}

#[test]
fn a_sentence_that_goes_to_nobody_leaves_the_voice_alone() {
    let mut bar = beside_a_film();
    bar.think([saying("The render is ready. "), Thought::Done]);
    bar.words("so what did he say");
    assert!(bar.outside().is_paused);
    bar.said("So what did he say?");
    assert_eq!((bar.outside().is_paused, bar.outside().hushes, bar.outside().told.len()), (false, 0, 4));
    assert_eq!(bar.talk.state().mode, Mode::Speaking);
    bar.think([saying("And so is the upload. ")]);
    assert_eq!(bar.outside().hushes, 0, "nothing takes the place of what it is saying");
}

/// The tasks have been stopped already, and the AI has to hear of that.
#[test]
fn a_stop_for_the_tasks_is_never_doubted() {
    let mut bar = beside_a_film();
    for said in ["Open the door!", "Send him away.", "Tell me the truth.", "Look at this.", "Close it.", "Read this."] {
        chat(&mut bar, said);
    }
    bar.think([background(1)]);
    bar.said("Stop.");
    assert_eq!((bar.outside().stopped.len(), bar.outside().told.len()), (1, 11));
}

#[test]
fn it_stops_saving_when_the_full_window_has_ended() {
    let now = || SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
    let mut bar = Bar::new();
    bar.tell(News::Saving(Some(Saving::Automatic)));
    let until = now() + 2;
    bar.think([Thought::Plan(vec![Window { hours: 5, used: 95.0, until: Some(until) }])]);
    bar.tell(News::Silence);
    assert!(bar.outside().saves);
    let told = FILM[..5].iter().filter(|said| chat(&mut bar, said)).count();
    assert_eq!(told, 4);
    while now() < until {
        std::thread::sleep(ms(20));
    }
    talk(&mut bar, "What time is it?", "Ten past nine. ");
    assert!(!bar.outside().saves);
}

#[test]
fn shows_that_it_was_not_sure_but_not_all_the_time() {
    let mut bar = small();
    for said in &FILM[..5] {
        chat(&mut bar, said);
    }
    assert!(bar.talk.state().is_unsure);
    bar.pass(ms(2_900));
    assert!(bar.talk.state().is_unsure);
    bar.pass(ms(100));
    assert!(!bar.talk.state().is_unsure);
    chat(&mut bar, "Because of the rain.");
    assert!(!bar.talk.state().is_unsure, "friends who go on talking");
    bar.pass(ms(28_000));
    chat(&mut bar, "It was a long way.");
    assert!(bar.talk.state().is_unsure);
}

#[test]
fn news_wait_for_one_another_and_for_an_answer() {
    let mut bar = Bar::new();
    bar.tell(News::Saving(Some(Saving::Automatic)));
    bar.said("Write to Sam.");
    let in_an_hour = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() + 3600;
    let plan = vec![Window { hours: 5, used: 52.0, until: Some(in_an_hour) }];
    bar.think([pro(), Thought::Plan(plan), saying("What do you want to say to him?"), Thought::Done]);
    bar.tell(News::Silence);
    assert_eq!(bar.outside().said, ["What do you want to say to him?"], "it would talk into their answer");
    talk(&mut bar, "That we are late.", "Sent. ");
    assert!(bar.outside().said[2].starts_with("Claude Pro is a small plan"), "{:?}", bar.outside().said);
    assert_eq!(bar.outside().said.len(), 3);
    bar.tell(News::Silence);
    assert!(bar.outside().said[3].starts_with("Your Claude plan is 52 percent used"), "{:?}", bar.outside().said);
}

#[test]
fn a_plan_that_they_no_longer_have_counts_for_nothing() {
    let mut bar = small();
    assert!(bar.outside().saves);
    bar.think([Thought::Account(None)]);
    assert!(!bar.outside().saves);
}

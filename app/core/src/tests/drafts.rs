//! The AI begins before the sentence is over.

use super::fakes::*;
use crate::words::words;
use crate::{Conversation, Deed, Halt, Hands, Known, Mode, News, Outcome, Parts, Screen, Sight, Things};
use parts::{Ears, Heard, Mind, Order, Thought, Voice};
use serde_json::json;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn bar() -> Bar {
    let mut bar = Bar::new();
    bar.set().can_hold = true;
    bar
}

#[test]
fn the_answer_is_ready_when_the_sentence_ends() {
    let mut bar = bar();
    bar.set().views = [picture("sea")].into();
    bar.pause("What is this");
    assert_eq!(bar.outside().told, [(text("What is this"), Some(text("sea")))]);
    assert!(bar.outside().is_holding);
    bar.think([saying("The sea. "), Thought::Doing(text("Looking")), asks("a", "Run a command")]);
    assert!(bar.outside().said.is_empty());
    let state = bar.talk.state();
    assert_eq!((state.reply.as_str(), state.doing.as_str(), state.question.as_ref()), ("", "", None));
    assert_eq!(state.mode, Mode::Listening);

    bar.tell(News::Heard(Heard::Said(text("What is this?"))));
    let outside = bar.outside();
    assert_eq!((outside.releases, outside.told.len(), outside.interrupts), (1, 1, 0));
    assert_eq!(outside.said.first(), Some(&text("The sea.")));
    assert_eq!((bar.question(), bar.talk.state().doing.as_str()), (Some("a"), "Looking"));
}

#[test]
fn a_sentence_that_goes_on_is_sent_whole() {
    let mut bar = bar();
    bar.pause("Delete this");
    bar.think([saying("Deleting it. "), Thought::Done]);
    bar.words("Delete this never");
    assert_eq!((bar.outside().interrupts, bar.outside().forgotten), (1, 1));
    assert!(bar.outside().said.is_empty());
    bar.said("Delete this never.");
    assert_eq!(bar.outside().told_texts(), ["Delete this", "Delete this never."]);
    assert!(bar.outside().said.is_empty());
    bar.think([saying("Okay. "), Thought::Done]);
    assert_eq!(bar.outside().said, ["Okay."]);
}

#[test]
fn the_last_words_decide() {
    let mut bar = bar();
    bar.pause("What can do that");
    bar.think([saying("Many things. ")]);
    bar.said("Who can do that?");
    assert_eq!(bar.outside().interrupts, 1);
    assert_eq!(bar.outside().told_texts().last(), Some(&"Who can do that?"));
    assert!(bar.outside().said.is_empty());
}

#[test]
fn what_has_not_left_waits_for_nothing() {
    let mut bar = bar();
    bar.set().look_takes = ms(60);
    bar.pause("What is this");
    assert!(bar.outside().told.is_empty());
    bar.said("What is this?");
    assert_eq!(bar.talk.state().mode, Mode::Thinking);
    assert!(!bar.outside().is_holding);
    bar.pass(ms(80));
    assert_eq!(bar.outside().told.len(), 1);

    bar.think([Thought::Done]);
    bar.set().look_takes = ms(60);
    bar.pause("What is that");
    bar.words("What is that man");
    bar.pass(ms(80));
    assert_eq!(bar.outside().told.len(), 1);
    assert!(!bar.outside().is_holding);
}

#[test]
fn nothing_is_sent_early_that_lacks_its_end() {
    let mut bar = bar();
    for said in ["Send it to", "Open Notes", "Stop", "Call me at 5"] {
        bar.pause(said);
        assert!(bar.outside().told.is_empty(), "{said}");
        bar.tell(News::ToggleMicrophone);
        bar.tell(News::ToggleMicrophone);
        bar.rest();
    }
    bar.think([saying("One moment ")]);
    bar.pause("What is this");
    assert!(bar.outside().told.is_empty(), "it is busy");
}

#[test]
fn somebody_who_looks_for_words_is_not_sent_again_and_again() {
    let mut bar = bar();
    bar.pause("I see");
    bar.pause("I see this mail");
    bar.pause("I see this mail again");
    assert_eq!(bar.outside().told.len(), 2);
    bar.said("I see this mail again.");
    assert_eq!(bar.outside().told.len(), 3);
}

#[test]
fn closing_the_microphone_takes_it_back() {
    let mut bar = bar();
    bar.pause("Delete this");
    bar.think([saying("Deleting. ")]);
    bar.tell(News::ToggleMicrophone);
    assert_eq!(bar.outside().interrupts, 1);
    assert!(bar.outside().said.is_empty());
}

/// The words lack nothing, and they are silent. It is ready a second before the ear is sure that this was all.
#[test]
fn what_does_no_harm_waits_only_for_a_moment() {
    for (said, after) in [
        ("What is this", Some(350)),
        ("The blue one", Some(750)),
        ("Delete the blue one", None),
        ("What is this and type hello", None),
    ] {
        let mut bar = bar();
        bar.pause(said);
        assert_eq!(bar.outside().told.len(), 1, "{said}");
        bar.pass(ms(after.unwrap_or(3000) - 40));
        assert!(bar.outside().lets_harmless.is_empty(), "{said}");
        bar.pass(ms(40));
        assert_eq!(bar.outside().lets_harmless.len(), usize::from(after.is_some()), "{said}");
        bar.hear([Heard::Begins]);
        assert_eq!(bar.outside().lets_harmless.last(), after.map(|_| &false), "{said}: they speak again");
        assert_eq!(bar.outside().interrupts, 0);
    }
}

#[test]
fn what_was_done_in_a_pause_stays_and_the_rest_is_told() {
    for (goes_on, told) in [(true, 2), (false, 1)] {
        let mut bar = bar();
        bar.pause("What is this");
        bar.pass(ms(400));
        bar.think([Thought::Doing(text("Clicking")), Thought::WentOut, saying("A garden. ")]);
        assert!(bar.outside().said.is_empty(), "nothing is said into their pause");
        if goes_on {
            bar.hear([Heard::Begins]);
            bar.words("What is this and who made it");
            assert_eq!(bar.outside().hands_wait, [true], "its next step waits for them");
            assert_eq!(bar.outside().releases, 0);
        }
        bar.said(if goes_on { "What is this and who made it?" } else { "What is this?" });
        bar.pass(ms(1500));
        assert_eq!((bar.outside().interrupts, bar.outside().told.len()), (0, told));
        assert_eq!(bar.outside().releases, 1);
        if goes_on {
            let told = bar.outside().told[1].0.clone();
            assert!(
                told.starts_with("What is this and who made it?\n(You had “What is this” of this already"),
                "{told}"
            );
        }
    }
}

/// The ear was too quick, and they go on. The first step is done already, so nothing begins anew.
#[test]
fn what_was_done_in_a_pause_stays_when_they_go_on_after_the_end() {
    let mut bar = bar();
    bar.pause("What is this");
    bar.pass(ms(400));
    bar.think([Thought::WentOut]);
    bar.said("What is this?");
    bar.pass(ms(700));
    bar.words("and who made it");
    assert_eq!((bar.outside().interrupts, bar.outside().hands_wait.last()), (0, Some(&true)));
    bar.said("And who made it?");
    bar.pass(ms(1500));
    assert_eq!(bar.outside().told_texts(), ["What is this", "And who made it?"]);
}

/// The ear had heard another word for a moment.
#[test]
fn nobody_hears_twice_what_was_begun_in_a_pause() {
    let mut bar = bar();
    bar.pause("What is this");
    bar.pass(ms(400));
    bar.think([Thought::WentOut]);
    bar.words("What is this and");
    bar.said("What is this?");
    bar.pass(ms(1500));
    assert_eq!((bar.outside().interrupts, bar.outside().told.len(), bar.outside().releases), (0, 1, 1));
}

#[test]
fn it_begins_in_a_pause_as_soon_as_the_answer_before_has_ended() {
    let mut bar = bar();
    bar.said("Where do I put it?");
    bar.think([saying("Which one do you mean? ")]);
    bar.tell(News::Silence);
    bar.pause("I mean the blue one");
    assert_eq!(bar.outside().told.len(), 1, "it is busy");
    bar.think([Thought::Done]);
    bar.rest();
    assert_eq!(bar.outside().told_texts(), ["Where do I put it?", "I mean the blue one"]);
    assert!(bar.outside().is_holding);
    bar.said("I mean the blue one.");
    assert_eq!(bar.outside().told.len(), 2);
    assert!(!bar.outside().is_holding);
}

/// They answer while the voice still asks.
#[test]
fn it_begins_while_the_voice_is_silent_for_them() {
    let mut bar = bar();
    bar.said("Where do I put it?");
    bar.think([saying("Which one do you mean? There are two of them. "), Thought::Done]);
    bar.words("I mean the blue one");
    assert!(bar.outside().is_paused);
    bar.pause("I mean the blue one");
    assert_eq!(bar.outside().told.len(), 2);
    bar.said("I mean the blue one.");
    assert!(bar.outside().is_paused, "the new answer takes the place of the old one");
    bar.think([saying("On the shelf. ")]);
    assert_eq!((bar.outside().hushes, bar.outside().said.last().cloned()), (1, Some(text("On the shelf."))));
}

/// Everything in every order: a mind that acts and speaks as fast as it can and hears of everything late, and a person who
/// goes on, stops, types, or is only noise.
#[test]
fn half_a_sentence_never_causes_anything() {
    let (mut early, mut joined, mut begun) = (0, 0, 0);
    for seed in 1..=400 {
        let world = World::live(seed, false);
        let outside = world.outside.borrow();
        let (last, told) = (outside.last.as_deref(), words(&outside.told).join(" "));
        assert!(last.is_none_or(|last| told.ends_with(last)), "{seed}: {last:?} was lost, it heard {told}");
        early += outside.early;
        begun += outside.begun.len();
        joined += u32::from(last.is_some_and(|last| told != last));
    }
    // Otherwise it proves nothing.
    assert!(early > 200, "only {early} sentences were sent before their end");
    assert!(begun > 40, "only for {begun} sentences something was done before their end");
    assert!(joined > 30, "only {joined} sentences went on after their end");
}

/// The same with an engine that knows some of the sentences, or a part of them, and says so sooner or later.
#[test]
fn every_sentence_is_carried_out_once_by_the_engine_or_the_ai() {
    let (mut early, mut by_engine, mut dropped, mut settled, mut broken_off) = (0, 0, 0, 0, 0);
    for seed in 1..=1500 {
        let world = World::live(seed, true);
        let outside = world.outside.borrow();
        let (told, carried) = (words(&outside.told).join(" "), outside.carried.join(" "));
        // A step of the sentence before can come between two of the last one.
        let is_carried = |last: &str| {
            let mut all = carried.split(' ');
            last.split(' ').all(|word| all.any(|one| one == word))
        };
        let is_done = |last: &str| told.ends_with(last) || is_carried(last);
        let last = outside.last.as_deref();
        assert!(last.is_none_or(is_done), "{seed}: {last:?} was lost, the AI heard {told}, the engine did {carried}");
        early += outside.early;
        by_engine += outside.carried.len();
        dropped += outside.dropped;
        settled += outside.settled;
        broken_off += outside.broken_off;
    }
    assert!(broken_off > 25, "only {broken_off} times something else took the place of the work");
    assert!(early > 500, "only {early} sentences were sent before their end");
    assert!(by_engine > 500, "only {by_engine} were carried out by the engine");
    assert!(dropped > 50, "only {dropped} times the AI had begun with one that the engine knew");
    assert!(settled > 100, "only {settled} answers were settled");
}

struct Chance(u64);

impl Chance {
    fn new(seed: u64) -> Chance {
        Chance(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 16
    }
    fn within(&mut self, least: u64, most: u64) -> u64 {
        least + self.next() % (most - least + 1)
    }
    fn one_in(&mut self, count: u64) -> bool {
        self.next().is_multiple_of(count)
    }
}

/// A mind that keeps the promises of `parts::Mind` and nothing more, the voice, and what went wrong.
#[derive(Default)]
struct Outsiders {
    /// On their way to the mind.
    orders: VecDeque<Order>,
    /// On its way from the mind or the screen.
    news: VecDeque<News>,
    /// What the mind still wants to do for the message it works on: the message, and what comes.
    plan: VecDeque<(String, &'static str)>,
    asked: BTreeMap<String, String>,
    held: Vec<String>,
    is_holding: bool,
    /// What does no harm goes out all the same, and for these beginnings of sentences it has.
    lets_harmless: bool,
    begun: BTreeSet<String>,
    ids: u32,
    said: Vec<String>,
    /// Everything the person has finished saying.
    meant: BTreeSet<String>,
    wrongs: Vec<String>,
    /// What the person has said last, if nothing has stopped it, and what the mind was told last.
    last: Option<String>,
    told: String,
    /// So many sentences came while the hands had to wait.
    early: u32,
    has_engine: bool,
    /// What the engine has carried out, by the words of it, and which of that were all the words it was asked for.
    carried: Vec<String>,
    whole: Vec<String>,
    /// So often the AI had to forget something that the engine has carried out, and so many answers were settled.
    dropped: u32,
    settled: u32,
    /// The end of the old work is on its way to the engine, and so often that was so.
    ends_old: bool,
    broken_off: u32,
}

impl Outsiders {
    fn thinks(&mut self, thought: Thought) {
        self.news.push_back(News::Thought(thought));
    }

    fn act(&mut self, text: &str) {
        self.check(text, "did something");
    }

    /// One sentence, or some of them that were said soon after each other.
    fn is_meant(&self, said: &[String]) -> bool {
        let is_one = |end: usize| self.meant.contains(&said[..end].join(" ")) && self.is_meant(&said[end..]);
        said.is_empty() || (1..=said.len()).any(is_one)
    }

    fn check(&mut self, text: &str, what: &str) {
        // Once something was done for a beginning, the rest of that counts too, but not before they have finished.
        let said = words(text);
        let begins_one = |last: &[String]| self.meant.iter().any(|all| all.starts_with(&last.join(" ")));
        let is_begun = self.begun.contains(&said.join(" "))
            && (0..said.len()).any(|end| self.is_meant(&said[..end]) && begins_one(&said[end..]));
        if !is_begun && !self.is_meant(&said) {
            self.wrongs.push(format!("{what} for “{text}”"));
        }
        if self.whole.contains(&words(text).join(" ")) {
            self.wrongs.push(format!("{what} for “{text}”, which the engine has carried out"));
        }
    }

    /// Always the same for the same words. The first word of some is all that it knows, and others it knows only at their end.
    fn knows(text: &str, is_over: bool) -> Known {
        let said = words(text);
        let kind = said.iter().flat_map(|word| word.bytes()).map(u32::from).sum::<u32>() % 5;
        let known = |count: usize| Known {
            steps: vec![json!({"type": "wait", "words": said[..count].join(" "), "whole": count == said.len()})],
            doing: text.into(),
            done: "something".into(),
            rest: said[count..].join(" "),
            ..Known::default()
        };
        match kind {
            0 if is_over => known(said.len()),
            0 => Known { more: true, ..Known::default() },
            1 => known(said.len()),
            2 => known(1),
            _ => Known::default(),
        }
    }

    fn obey(&mut self, order: Order) {
        match order {
            Order::Tell { text, .. } => {
                // What follows says what is done already.
                let text = text.lines().next().unwrap_or_default().to_string();
                self.early += u32::from(self.is_holding);
                self.told.clone_from(&text);
                // The newest message counts, and it can want everything at once.
                let steps = ["show", "say", "act", "ask", "say", "act", "done"];
                let ends = ["show", "do", "act", "say", "settle", "look", "done"];
                // One step takes long, and they say something else meanwhile.
                let long = [&["do"][..], &["wait"; 40], &["act", "say", "done"]].concat();
                self.ids += 1;
                let steps = match self.ids % 4 {
                    1 if self.has_engine => &long[..],
                    0 | 2 if self.has_engine => &ends,
                    _ => &steps,
                };
                self.plan = steps.iter().map(|step| (text.clone(), *step)).collect();
            }
            Order::Hold => {
                (self.is_holding, self.lets_harmless) = (self.plan.is_empty(), false);
                self.thinks(Thought::Holds(self.is_holding));
            }
            Order::Wait => (self.is_holding, self.lets_harmless) = (true, false),
            Order::Harmless(on) => self.lets_harmless = on && self.is_holding,
            Order::Forget => {}
            Order::Release => {
                self.is_holding = false;
                for text in std::mem::take(&mut self.held) {
                    self.act(&text);
                }
            }
            Order::Interrupt => {
                let told = words(&self.told).join(" ");
                self.dropped += u32::from(self.carried.last().is_some_and(|carried| told.starts_with(carried)));
                self.plan.clear();
                self.held.clear();
                self.asked.clear();
                self.is_holding = false;
                self.thinks(Thought::Done);
            }
            Order::Answer { id, allow } => {
                if let Some(text) = self.asked.remove(&id)
                    && allow
                {
                    self.act(&text);
                }
            }
            Order::Start | Order::StopTask(_) | Order::WorksAlone(_) | Order::SavesUsage(_) => {}
            Order::SignIn | Order::CancelSignIn => {}
        }
    }

    fn step(&mut self) {
        let Some((text, step)) = self.plan.pop_front() else { return };
        match step {
            // In words that nobody takes for its echo when the person says them.
            "say" => self.thinks(saying(&format!("({}). ", words(&text).join("x ") + "x"))),
            // It waits, or goes out before they have finished.
            "show" if self.is_holding && !self.lets_harmless => self.plan.push_front((text, "show")),
            "show" if self.is_holding => {
                self.begun.insert(words(&text).join(" "));
                self.thinks(Thought::WentOut);
            }
            "show" => {}
            "act" if self.is_holding => self.held.push(text),
            "act" => self.act(&text),
            "do" => self.thinks(Thought::Doing("Clicking".into())),
            "wait" => {}
            "look" => self.thinks(Thought::Doing("Looking at the screen".into())),
            "settle" => {
                self.settled += 1;
                self.thinks(Thought::Settled);
            }
            "ask" => {
                self.ids += 1;
                let id = self.ids.to_string();
                self.asked.insert(id.clone(), text.clone());
                self.thinks(asks(&id, &text));
            }
            _ => self.thinks(Thought::Done),
        }
    }
}

#[derive(Clone)]
struct Outsider(Rc<RefCell<Outsiders>>);

impl Mind for Outsider {
    fn order(&mut self, order: Order) {
        let mut outside = self.0.borrow_mut();
        if outside.ends_old && matches!(order, Order::Tell { .. }) {
            outside.wrongs.push("told while the end of the old work could still end the new".into());
        }
        outside.orders.push_back(order);
    }
}

impl Voice for Outsider {
    fn say(&mut self, sentence: &str) {
        self.0.borrow_mut().said.push(sentence.into());
    }
    fn hush(&mut self) {}
    fn pause(&mut self) {}
    fn resume(&mut self) {}
}

impl Ears for Outsider {
    fn open(&mut self) {}
    fn close(&mut self) {}
    fn learn(&mut self, _: &str, _: bool) {}
}

impl Screen for Outsider {
    fn warm(&mut self) {}
    fn look(&mut self) {
        self.0.borrow_mut().news.push_back(News::Seen(Sight::Same));
    }
    fn forget(&mut self) {}
}

impl Hands for Outsider {
    fn apps(&mut self) -> Arc<Vec<String>> {
        Arc::default()
    }
    fn front(&mut self) -> Option<String> {
        None
    }
    fn stay_ready(&mut self, _: bool) {}
    fn get_ready(&mut self) {}
    fn look(&mut self, id: u64) {
        self.0.borrow_mut().news.push_back(News::Things { id, things: Some(Things::default()) });
    }
    fn look_in(&mut self, id: u64, _: &str) {
        self.0.borrow_mut().news.push_back(News::Things { id, things: None });
    }
    fn folders(&mut self, _: &str) {
        self.0.borrow_mut().news.push_back(News::Folders(Vec::new()));
    }
    fn act(&mut self, id: u64, deed: &Deed, _: Option<&str>) {
        let mut outside = self.0.borrow_mut();
        if outside.ends_old {
            outside.wrongs.push("a step of the eye that ends with the old work".into());
        }
        let Deed::Steps(steps) = deed else { return outside.wrongs.push(format!("{deed:?}")) };
        let carried = steps[0]["words"].as_str().unwrap().to_string();
        if steps[0]["whole"] == true {
            outside.whole.push(carried.clone());
        }
        outside.carried.push(carried);
        outside.news.push_back(News::Acted { id, outcome: Outcome::Done });
    }
    fn handled(&mut self, id: u64, _: Duration) {
        self.0.borrow_mut().news.push_back(News::Handled { id, done: Vec::new() });
    }
    fn clear_step(&mut self, id: u64, _: &str, _: Option<&str>) {
        self.0.borrow_mut().news.push_back(News::Known { id, known: crate::Known::default() });
    }
    fn order(&mut self, id: u64, text: &str, _: Option<&str>, is_over: bool) {
        self.0.borrow_mut().news.push_back(News::Known { id, known: Outsiders::knows(text, is_over) });
    }
    fn learn(&mut self, _: &str, _: &str) {}
    fn wrong(&mut self, _: bool) {}
    fn has_learnt(&self) -> bool {
        false
    }
    fn leave(&mut self, _: u64) {}
    fn halt(&mut self, _: Halt) {}
    fn lift(&mut self, id: u64) {
        self.0.borrow_mut().news.push_back(News::Lifted { id, done: true });
    }
    fn break_off(&mut self, id: u64) {
        {
            let mut outside = self.0.borrow_mut();
            if outside.news.iter().any(|news| matches!(news, News::Acted { .. })) {
                outside.wrongs.push("its own step was under way when the old work was ended".into());
            }
            (outside.ends_old, outside.broken_off) = (true, outside.broken_off + 1);
        }
        self.lift(id);
    }
    fn they_speak(&mut self) {}
}

struct World {
    outside: Rc<RefCell<Outsiders>>,
    talk: Conversation,
    chance: Chance,
    now: Instant,
    /// So many have been said.
    sentences: usize,
}

impl World {
    /// Somebody says some sentences, and everything comes to its end. Whatever went wrong on the way fails here.
    fn live(seed: u64, has_engine: bool) -> World {
        let mut world = World::new(seed, has_engine);
        world.settle();
        for _ in 0..world.chance.within(1, 3) {
            world.speak();
        }
        (0..60).for_each(|_| world.settle());
        {
            let outside = world.outside.borrow();
            assert!(outside.wrongs.is_empty(), "{seed}: {:?}", outside.wrongs);
            assert!(!outside.is_holding, "{seed}: its hands wait for ever");
            assert_ne!(world.talk.state().mode, Mode::Thinking, "{seed}: it thinks for ever");
        }
        world
    }

    fn new(seed: u64, has_engine: bool) -> World {
        let it = Outsider(Rc::default());
        it.0.borrow_mut().has_engine = has_engine;
        let parts = Parts {
            ears: Box::new(it.clone()),
            voice: Box::new(it.clone()),
            mind: Box::new(it.clone()),
            screen: Box::new(it.clone()),
            hands: has_engine.then(|| Box::new(it.clone()) as Box<dyn Hands>),
            habits: None,
            usage: None,
        };
        let talk = Conversation::new(parts, "Claude");
        let mut world = World { outside: it.0, talk, chance: Chance::new(seed), now: Instant::now(), sentences: 0 };
        world.tell(News::WorksAlone(seed.is_multiple_of(2)));
        world.tell(News::Begin);
        world.tell(News::Thought(Thought::Ready));
        world
    }

    fn tell(&mut self, news: News) {
        self.talk.handle(news, self.now);
    }

    fn hear(&mut self, heard: Heard) {
        self.tell(News::Heard(heard));
    }

    /// Time passes: orders and thoughts arrive, each in their order, and the mind takes some of its steps in between.
    fn settle(&mut self) {
        for _ in 0..self.chance.within(1, 12) {
            self.now += ms(self.chance.within(0, 40));
            match self.chance.within(0, 2) {
                0 => {
                    let order = self.outside.borrow_mut().orders.pop_front();
                    order.into_iter().for_each(|order| self.outside.borrow_mut().obey(order));
                }
                1 => {
                    let news = self.outside.borrow_mut().news.pop_front();
                    if matches!(news, Some(News::Lifted { .. })) {
                        self.outside.borrow_mut().ends_old = false;
                    }
                    self.tell(news.unwrap_or(News::Clock));
                }
                _ => self.outside.borrow_mut().step(),
            }
        }
        let said = std::mem::take(&mut self.outside.borrow_mut().said);
        for sentence in said.iter().filter_map(|sentence| sentence.strip_prefix('(')) {
            let sentence = sentence.split(')').next().unwrap_or_default();
            self.outside.borrow_mut().check(&sentence.replace('x', ""), "said something");
        }
        if self.chance.one_in(2) {
            self.tell(News::Silence);
        }
    }

    fn speak(&mut self) {
        let mut all = vec!["kindly", "tidy", "this", "folder", "now", "carefully", "never"];
        let mut said: Vec<&str> = Vec::new();
        // Half of them order something else than what the AI is at.
        let begins =
            [["softly", "slowly", "neatly"], ["finish", "summarize", "translate"]][self.chance.within(0, 1) as usize];
        let first = begins[self.sentences];
        self.sentences += 1;
        if self.outside.borrow().has_engine {
            // Or nobody could tell a sentence that is said twice from one that is done twice. And the eye itself takes "now"
            // for politeness.
            all[4] = "gladly";
            said.push(first);
        } else if self.chance.one_in(2) {
            said.push(first);
        }
        self.hear(Heard::Begins);
        self.settle();
        for _ in 0..self.chance.within(1, 5) {
            said.push(all.remove(self.chance.within(0, all.len() as u64 - 1) as usize));
            let text = said.join(" ");
            self.hear(Heard::Words(text.clone()));
            self.settle();
            if self.chance.one_in(2) {
                self.hear(Heard::Breath(text.clone()));
                self.hear(Heard::Pause(text));
                for _ in 0..self.chance.within(0, 6) {
                    self.settle();
                }
            }
            if self.chance.one_in(12) {
                self.outside.borrow_mut().last = None;
                return self.tell(News::Stop);
            }
        }
        // Heard once more, it can be another word.
        if self.chance.one_in(4) && !self.outside.borrow().has_engine {
            said.pop();
            said.push("gently");
        }
        let said = said.join(" ");
        self.outside.borrow_mut().meant.insert(said.clone());
        // The AI may have it without the "please" behind it.
        self.outside.borrow_mut().meant.extend(said.strip_suffix(" please").map(String::from));
        self.outside.borrow_mut().last = Some(said.clone());
        self.hear(Heard::Said(said[..1].to_uppercase() + &said[1..] + "."));
        self.settle();
    }
}

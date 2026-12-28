//! Whole talks, in the way people speak: with pauses, second thoughts and impatience. The ear, the voice, the engine and the AI take the
//! time that they really take. Nothing may be said twice, done twice, lost or silent. The same as `TalksTests.swift`.

use super::fakes::*;
use crate::{Known, Mode, News};
use parts::{Heard, Thought};
use serde_json::json;
use std::collections::VecDeque;

/// What the AI does for a sentence: so many milliseconds after the step before, this.
type Plan = Vec<(u64, Thought)>;

struct Talk {
    bar: Bar,
    /// By the first of these words that is in the sentence.
    plans: Vec<(&'static str, Plan)>,
    plan: VecDeque<(u64, Thought)>,
    /// The next step of the plan comes in so many milliseconds.
    comes: u64,
    /// Until then the voice says what it has got.
    speaks: u64,
    seen: Seen,
    time: u64,
    /// What happened, with the time.
    log: Vec<(u64, String)>,
}

#[derive(Default)]
struct Seen {
    waits: usize,
    said: usize,
    told: usize,
    did: usize,
    order: usize,
    interrupts: u32,
    speaks: usize,
    doing: String,
}

const STEP: u64 = 20;

impl Talk {
    fn new(plans: Vec<(&'static str, Plan)>) -> Talk {
        let mut bar = Bar::new();
        bar.set().can_hold = true;
        bar.set().knowing_takes = ms(60);
        bar.set().act_takes = ms(120);
        bar.set().look_takes = ms(80);
        bar.set().lift_takes = ms(5);
        Talk { bar, plans, plan: VecDeque::new(), comes: 0, speaks: 0, seen: Seen::default(), time: 0, log: Vec::new() }
    }

    fn note(&mut self, what: String) {
        self.log.push((self.time, what));
    }

    /// Time passes for everybody.
    fn pass(&mut self, time: u64) {
        for _ in 0..time / STEP {
            self.bar.pass(ms(STEP));
            self.time += STEP;
            self.look();
            self.voice();
            self.mind();
        }
    }

    fn voice(&mut self) {
        let (count, is_paused) = (self.bar.outside().said.len(), self.bar.outside().is_paused);
        if self.speaks > 0 && !is_paused {
            self.speaks -= STEP.min(self.speaks);
            if self.speaks == 0 {
                self.bar.tell(News::Silence);
            }
        }
        let new = self.bar.outside().said[self.seen.said..count].to_vec();
        for said in new {
            self.speaks += 300 + 60 * said.len() as u64;
            self.note(format!("EYE: {said}"));
        }
        self.seen.said = count;
    }

    fn mind(&mut self) {
        let (told, interrupts) = (self.bar.outside().told.len(), self.bar.outside().interrupts);
        if interrupts > self.seen.interrupts {
            // Whoever is interrupted waits for nobody any more.
            (self.seen.interrupts, self.seen.waits) = (interrupts, self.bar.outside().hands_wait.len());
            self.plan.clear();
            self.note("AI is interrupted".into());
        }
        if told > self.seen.told {
            self.seen.told = told;
            let text = self.bar.outside().told[told - 1].0.clone();
            let plan = self.plans.iter().find(|(words, _)| text.to_lowercase().contains(words));
            self.plan =
                plan.map_or(vec![(2000, saying("(nothing)")), (0, Thought::Done)], |plan| plan.1.clone()).into();
            self.comes = self.plan.front().map_or(0, |step| step.0);
            self.note(format!("AI hears: {text}"));
        }
        self.comes = self.comes.saturating_sub(STEP);
        while self.comes == 0 && !self.plan.is_empty() {
            let waits = self.bar.outside().is_holding || self.hands_wait();
            if waits && matches!(self.plan[0].1, Thought::Doing(_)) {
                return;
            }
            let (_, thought) = self.plan.pop_front().unwrap();
            if !matches!(thought, Thought::Done) {
                self.note(format!("AI: {thought:?}"));
            }
            self.bar.think([thought]);
            self.comes = self.plan.front().map_or(0, |step| step.0);
        }
    }

    fn hands_wait(&self) -> bool {
        self.bar.outside().hands_wait[self.seen.waits..].last() == Some(&true)
    }

    fn look(&mut self) {
        let (doing, order, speaks) = {
            let outside = self.bar.outside();
            let order = outside.order[self.seen.order..].to_vec();
            (self.bar.talk.state().doing.clone(), order, outside.speaks.len())
        };
        self.seen.order += order.len();
        for what in order.iter().filter(|what| *what != "told" && *what != "act") {
            self.note(format!("engine: {what}"));
        }
        let did = self.bar.outside().did[self.seen.did..].to_vec();
        self.seen.did += did.len();
        for deed in did {
            self.note(format!("hands: {deed:?}"));
        }
        if speaks > self.seen.speaks {
            self.seen.speaks = speaks;
            self.note("engine: they speak".into());
        }
        if doing != self.seen.doing {
            self.note(format!("shows: {doing:?}"));
            self.seen.doing = doing;
        }
    }

    /// `|` is a pause in which they think.
    fn says(&mut self, sentence: &str) {
        self.says_and_ends(sentence, None);
    }

    /// The ear hears the whole of it once more at the end, and then it can be other words.
    fn says_and_ends(&mut self, sentence: &str, ends: Option<&str>) {
        self.note(format!("THEY: {sentence}"));
        let mut said = String::new();
        for (part, words) in sentence.split('|').enumerate() {
            self.bar.tell(News::Heard(Heard::Begins));
            self.pass(if part == 0 { 400 } else { 200 });
            for word in words.split_whitespace() {
                said += if said.is_empty() { "" } else { " " };
                said += word;
                self.bar.tell(News::Heard(Heard::Words(said.trim_end_matches(['.', '?', '!', ',']).into())));
                self.pass(240);
            }
            let heard = said.trim_end_matches(['.', '?', '!', ',']).to_string();
            self.bar.tell(News::Heard(Heard::Breath(heard.clone())));
            self.pass(160);
            self.bar.tell(News::Heard(Heard::Pause(heard)));
            self.pass(700);
        }
        self.note("(the ear is sure that it is over)".into());
        self.bar.tell(News::Heard(Heard::Said(ends.unwrap_or(&said).into())));
        self.pass(STEP);
    }

    /// What was said, done and told, in its order, without the steps of the AI and the labels.
    fn came(&self) -> Vec<String> {
        let kinds = ["AI hears", "AI is", "EYE", "hands", "engine: break", "engine: halt", "engine: lift"];
        let is_one = |what: &&String| kinds.iter().any(|kind| what.starts_with(kind));
        self.log.iter().map(|(_, what)| what).filter(is_one).cloned().collect()
    }

    /// Everything with its time, to read.
    fn written(&self) -> String {
        self.log.iter().map(|(time, what)| format!("{:7.2}  {what}\n", *time as f64 / 1000.0)).collect()
    }
}

fn doing(what: &str) -> Thought {
    Thought::Doing(text(what))
}

fn knows(text: &str, is_over: bool) -> Known {
    let said = text.trim_end_matches(['.', '?', '!']).to_lowercase();
    let step = |kind: &str, name: &str| vec![json!({"type": kind, "name": name})];
    let press = |name: &str, rest: &str| Known {
        steps: step("click", name),
        doing: format!("Clicking {name}"),
        done: format!("clicked “{name}”"),
        rest: rest.into(),
        again: !rest.is_empty(),
        ..Known::default()
    };
    match said.as_str() {
        "open the chats" => press("Chats", "the chats"),
        "the chats" if is_over => Known { steps: vec![json!({"type": "wait", "ms": 1})], ..Known::default() },
        "the chats" => Known { more: true, ..Known::default() },
        "skip the ad" => Known {
            steps: vec![json!({"type": "click", "name": "Skip", "within": 20})],
            doing: "Skip the ad".into(),
            done: "clicked “Skip”".into(),
            ..Known::default()
        },
        _ => Known::default(),
    }
}

/// They ask for something, and this comes of it.
fn plays(knows_plans: Vec<(&'static str, Plan)>, act: impl Fn(&mut Talk), expected: &[&str]) {
    let mut talk = Talk::new(knows_plans);
    talk.bar.set().knows = knows;
    act(&mut talk);
    assert_eq!(talk.came(), expected, "\n{}", talk.written());
    assert_eq!(talk.bar.talk.state().doing, "", "a label that is stuck\n{}", talk.written());
}

fn quick(says: &str) -> Plan {
    vec![(2500, doing("Clicking")), (400, saying(says)), (0, Thought::Done)]
}

/// It presses something, and then it watches what comes of it.
fn game() -> Plan {
    let watch = doing("Watching the screen");
    let begins = vec![(3000, doing("Clicking")), (600, doing("Thinking")), (2000, watch)];
    let ends = vec![(18_000, doing("Thinking")), (2000, saying("It is done. ")), (0, Thought::Done)];
    [begins, ends].concat()
}

fn plans() -> Vec<(&'static str, Plan)> {
    vec![
        ("slow", vec![(14_000, doing("Clicking")), (400, saying("There it is. ")), (0, Thought::Done)]),
        ("close", quick("Closed. ")),
        ("mail", quick("Here is your mail. ")),
        ("letter", quick("The letter is open. ")),
        ("game", game()),
        ("weather", vec![(3000, saying("Sunny. ")), (0, Thought::Done)]),
        ("note", quick("It is written. Shall I send it? ")),
        ("yes", quick("Sent. ")),
        (
            "explain",
            vec![
                (1500, saying("It is a tax on goods from abroad. ")),
                (300, saying("Who buys them pays it. ")),
                (0, Thought::Done),
            ],
        ),
    ]
}

#[test]
fn a_pause_first_and_then_the_end() {
    let expected = [
        "AI hears: Open the letter",
        "AI is interrupted",
        "AI hears: Open the letter to Kim",
        "EYE: The letter is open.",
    ];
    plays(plans(), |talk| (talk.says("Open the letter | to Kim."), talk.pass(5000)).1, &expected);
}

#[test]
fn going_on_after_the_ear_was_sure() {
    let act = |talk: &mut Talk| {
        talk.says("Open the letter.");
        talk.pass(500);
        talk.says("to Kim.");
        talk.pass(5000);
    };
    let expected = [
        "AI hears: Open the letter",
        "AI is interrupted",
        "AI hears: Open the letter, to Kim",
        "EYE: The letter is open.",
    ];
    plays(plans(), act, &expected);
}

#[test]
fn many_pauses_cost_little() {
    let act = |talk: &mut Talk| {
        talk.says("Can you | open the | uh | letter | to Kim?");
        talk.pass(5000);
    };
    let expected = [
        "AI hears: Can you open the uh letter",
        "AI is interrupted",
        "AI hears: Can you open the uh letter to Kim",
        "EYE: The letter is open.",
    ];
    plays(plans(), act, &expected);
}

#[test]
fn taking_it_back_while_it_watches() {
    let act = |talk: &mut Talk| {
        talk.says("Play the game.");
        talk.pass(7000);
        talk.says("No, not that one, close it.");
        talk.pass(5000);
    };
    let expected =
        ["AI hears: Play the game", "engine: break off", "AI hears: No, not that one, close it.", "EYE: Closed."];
    plays(plans(), act, &expected);
}

#[test]
fn a_second_thought_while_it_watches() {
    let act = |talk: &mut Talk| {
        talk.says("Play the game.");
        talk.pass(7000);
        talk.says("Actually, | open my mail.");
        talk.pass(5000);
    };
    let expected = [
        "AI hears: Play the game",
        "engine: break off",
        "AI hears: Actually, open my mail.",
        "EYE: Here is your mail.",
    ];
    plays(plans(), act, &expected);
}

/// It has asked them something, and they think aloud before they answer.
#[test]
fn a_yes_that_comes_later() {
    for (time, told) in
        [(500, vec!["AI is interrupted", "AI hears: Let me see, yes, please"]), (5000, vec!["AI hears: Yes, please"])]
    {
        let act = |talk: &mut Talk| {
            talk.says("Write a note to Kim.");
            talk.pass(7000);
            talk.says("Let me see.");
            talk.pass(time);
            talk.says("Yes, please.");
            talk.pass(5000);
        };
        let begins =
            ["AI hears: Write a note to Kim", "EYE: It is written.", "EYE: Shall I send it?", "AI hears: Let me see"];
        plays(plans(), act, &[&begins[..], &told, &["EYE: Sent."]].concat());
    }
}

#[test]
fn hurrying_it_costs_nothing() {
    let act = |talk: &mut Talk| {
        talk.says("Play the game.");
        talk.pass(1000);
        talk.says("Hello?");
        talk.pass(3000);
        talk.says("Come on.");
        talk.pass(1000);
        talk.says("Okay.");
        talk.pass(16_500);
    };
    // Not once more for the "come on" five seconds later.
    let still = "EYE: Still on it.";
    plays(plans(), act, &["AI hears: Play the game", still, still, "EYE: It is done."]);
}

#[test]
fn a_stop_in_the_middle_and_then_something_new() {
    let act = |talk: &mut Talk| {
        talk.says("Play the game.");
        talk.pass(6000);
        talk.says("Stop.");
        talk.pass(12_000);
        talk.says("Open my mail.");
        talk.pass(5000);
    };
    let expected = [
        "AI hears: Play the game",
        "engine: halt talk",
        "AI is interrupted",
        "engine: lift",
        "AI hears: Open my mail.",
        "EYE: Here is your mail.",
    ];
    plays(plans(), act, &expected);
}

#[test]
fn an_order_on_top_and_a_question_end_nothing() {
    for (said, answer) in [("And then open my mail.", "Here is your mail."), ("What is the weather?", "Sunny.")] {
        let act = |talk: &mut Talk| {
            talk.says("Play the game.");
            talk.pass(7000);
            talk.says(said);
            talk.pass(5000);
        };
        let expected = [text("AI hears: Play the game"), format!("AI hears: {said}"), format!("EYE: {answer}")];
        plays(plans(), act, &expected.each_ref().map(String::as_str));
    }
}

/// "This takes me a moment." "Okay."
#[test]
fn an_ai_that_takes_long_is_not_disturbed_by_an_okay() {
    let act = |talk: &mut Talk| {
        talk.says("Open the slow page.");
        talk.pass(8500);
        talk.says("Okay.");
        talk.pass(6000);
    };
    plays(plans(), act, &["AI hears: Open the slow page", "EYE: This takes me a moment.", "EYE: There it is."]);
}

#[test]
fn a_film_during_an_answer_takes_nothing_away() {
    let act = |talk: &mut Talk| {
        talk.says("Explain a tariff.");
        talk.pass(1900);
        talk.says("He never came back to her.");
        talk.pass(3000);
        assert!(!talk.bar.outside().is_paused && talk.bar.outside().hushes == 0, "the voice goes on");
    };
    let expected = [
        "AI hears: Explain a tariff",
        "EYE: It is a tax on goods from abroad.",
        "EYE: Who buys them pays it.",
        "AI hears: He never came back to her.",
    ];
    plays(plans(), act, &expected);
}

#[test]
fn the_answer_comes_while_they_ask_whether_it_is_there() {
    let act = |talk: &mut Talk| {
        talk.says("What is the weather?");
        talk.pass(1300);
        talk.says("Hello? | Are you there?");
        talk.pass(3000);
        talk.says("Hello?");
        talk.pass(1000);
    };
    plays(plans(), act, &["AI hears: What is the weather", "EYE: Sunny.", "EYE: I'm here."]);
}

#[test]
fn what_the_engine_did_too_early_is_told() {
    let act = |talk: &mut Talk| {
        talk.says_and_ends("Open the chats.", Some("Close the chats."));
        talk.pass(5000);
    };
    let press = r#"hands: Steps([Object {"name": String("Chats"), "type": String("click")}])"#;
    let told = "AI hears: Close the chats.\n(Since your last answer, done for me without you: clicked “Chats”.)";
    plays(plans(), act, &[press, told, "EYE: Closed."]);
}

/// Some sentences after one another, with short and long pauses between them, 300 times others.
#[test]
fn every_talk_comes_to_its_end() {
    let orders = [
        "Open the letter.",
        "Open the letter | to Kim.",
        "Play the game.",
        "Open my mail.",
        "Open the chats.",
        "Scroll down.",
        "Skip the ad.",
        "Close it.",
        "Open the slow page.",
    ];
    let others = [
        "Hello?",
        "Come on.",
        "Okay.",
        "Stop.",
        "Is it done?",
        "What is the weather?",
        "No.",
        "And then scroll down.",
        "He never came back.",
        "No, open my mail.",
        "Actually, open my mail.",
        "Don't stop.",
        "Yes, please.",
        "Press the button.",
        "Write a note to Kim.",
    ];
    let mut seed: u64 = 7;
    let mut one_of = move |count: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 20) as usize % count
    };
    for round in 0..300 {
        let mut talk = Talk::new(plans());
        talk.bar.set().knows = knows;
        talk.bar.set().can_hold = one_of(3) > 0;
        for _ in 0..2 + one_of(4) {
            let said = if one_of(5) < 3 { orders[one_of(orders.len())] } else { others[one_of(others.len())] };
            // The button comes late.
            talk.bar.set().act_takes = ms(if said == "Skip the ad." { 12_000 } else { 120 });
            talk.says(said);
            talk.bar.set().act_takes = ms(120);
            talk.pass([100, 700, 2500, 5000, 9500][one_of(5)]);
        }
        talk.pass(45_000);
        let state = talk.bar.talk.state();
        let is_over = state.doing.is_empty() && state.mode != Mode::Thinking;
        let is_free = !talk.hands_wait() && !talk.bar.outside().is_paused;
        assert!(is_over && is_free, "{round}: something never ends\n{}", talk.written());

        let last = talk.log.iter().rposition(|(_, what)| what.starts_with("THEY")).unwrap();
        let said = talk.log[last].1.trim_start_matches("THEY: ");
        let begins = said.split(" |").next().unwrap().trim_end_matches('.').to_lowercase();
        let came: Vec<&str> = talk.log[last..].iter().map(|(_, what)| what.as_str()).collect();
        let is_answer = |what: &&str| {
            let is_told = what.starts_with("AI hears") && what.to_lowercase().contains(&begins);
            is_told || what.starts_with("hands") || *what == "EYE: Still on it."
        };
        assert!(!orders.contains(&said) || came.iter().any(is_answer), "{round}: it was lost\n{}", talk.written());
        let is_quiet = came.iter().skip(1).all(|what| !what.starts_with("EYE") && !what.starts_with("hands"));
        assert!(said != "Stop." || is_quiet, "{round}: it goes on after a stop\n{}", talk.written());
    }
}

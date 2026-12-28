//! Does what `Reflexes` finds in a sentence, one thing after the other, as soon as the person pauses.

use crate::apps::Apps;
use crate::aside::{is_meant, is_order};
use crate::ending::Ending;
use crate::habits::{self, Habit, Habits, Step, phrase};
use crate::hands::{Deed, Folder, Halt, Handled, Hands, Known, Outcome, Thing, Things};
use crate::likeness::plain;
use crate::reflexes::{Moment, Reflex, Reflexes, Rest, wants_hands, words};
use crate::system::{System, is_for_passwords};
use crate::words::words as said;
use serde_json::Value;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A list older than this is read again before a click, and an even older one before anything is made of it.
const FRESH: Duration = Duration::from_millis(500);
const KNOWN: Duration = Duration::from_secs(1);
const ACTED_FOR: Duration = Duration::from_secs(60);
/// What was done stays to be read for so long. Longer, and it looks as if it was stuck there.
const SHOWN_FOR: Duration = Duration::from_millis(400);
const SCROLL_EVERY: Duration = Duration::from_millis(500);
const MOST_SCROLLS: u32 = 60;
/// So long the AI waits for the list of what can be used, and so long is that.
const LIST_TAKES: Duration = Duration::from_millis(450);
const MOST_LISTED: usize = 90;
/// Of an app that is not in front.
const MOST_ELSEWHERE: usize = 60;
/// For so long the app in which the AI has worked last can still be meant when another one is in front.
const USED_FOR: Duration = Duration::from_secs(120);
/// A menu takes a moment to open. So often it is looked for what is in it.
const APPEARS_WITHIN: Duration = Duration::from_millis(1500);
const LOOK_AGAIN: Duration = Duration::from_millis(60);
/// So long the AI waits for the engine to say whether it knows an order, for which that may have to look at the screen. Then it begins,
/// and its hands wait. Whatever it begins in vain costs something of the plan.
const KNOWING_TAKES: Duration = Duration::from_millis(300);
/// So many words of the next step show that the one before it is over.
const BEGUN: usize = 2;
/// The AI only looks or waits, in the words in which every AI tells of that.
const LOOKING: &[&str] = &[
    "Looking at the screen",
    "Looking for the right button",
    "Waiting for the screen to change",
    "Watching the screen",
    "Waiting",
    "Thinking",
    "Reading its notes",
    "Making a note",
    "Sorting its memory",
];
/// What it does with its hands, in the same words. The engine knows each of these steps.
#[rustfmt::skip]
const BY_ENGINE: &[&str] = &[
    "clicking", "typing", "pressing keys", "scrolling", "dragging", "moving the pointer", "using the mouse", "working it out",
];
/// Words that ask for the same: what they name comes up. And "play" and "pause" are one key.
#[rustfmt::skip]
const SAME: &[&[&str]] = &[
    &["open", "launch", "switch", "go", "start", "show", "bring", "take", "click", "press", "tap", "hit", "select", "choose", "pick",
      "find", "look", "view", "play", "use", "make", "create", "add"],
    &["play", "pause"],
];
/// It says that it could not do it.
const REGRETS: &[&str] = &["sorry", "cannot", "cant", "couldnt", "unable", "failed", "unfortunately"];

/// One sentence and what has become of it. The conversation holds on to it until the AI has heard of it.
#[derive(Clone, Default)]
pub struct Sentence(Rc<RefCell<Heard>>);

#[derive(Default)]
struct Heard {
    text: String,
    moment: Moment,
    /// So many of its words have been dealt with.
    read: usize,
    last: Option<Deed>,
    rest: Rest,
    done: Vec<String>,
    troubles: Vec<String>,
    /// Something did not work. The AI has to do it.
    failed: bool,
    /// Only the person can help. Nothing more is tried for this sentence.
    refused: bool,
    /// It put an end to "keep going".
    ended_scroll: bool,
    /// What the engine was asked about the words that are left.
    asked: Option<Asked>,
    /// Its words as they were heard last, and how many of them were the same the time before. The last ones can still change.
    heard: Vec<String>,
    steady: usize,
    /// The words behind those that have been dealt with. They show where to go on when the recogniser changes its mind.
    next: Vec<String>,
    /// All words as they were heard when the first thing was done for them.
    begun: Vec<String>,
    /// They are part of another sentence now, or were heard wrong. What was still under way for them is told with the next one.
    is_taken_back: bool,
    /// What the engine was asked about while they spoke.
    asked_meanwhile: Vec<String>,
    /// The engine has carried it out, or a part of it.
    by_engine: bool,
    /// The engine has only opened what the AI needs for it. All of its words are for the AI, and those that still come too.
    is_question: bool,
}

struct Asked {
    text: String,
    /// It was told that no more words come.
    is_over: bool,
    /// The AI still waits for the answer.
    is_waited_for: bool,
    answer: Option<Known>,
}

impl Heard {
    fn is_over(&self) -> bool {
        self.refused || self.failed
    }

    /// Something went wrong for it. Once they have taken it back, that is told with the next sentence, like what was done.
    fn regret(&mut self, trouble: String, untold: &mut Vec<String>) {
        if self.is_taken_back { untold } else { &mut self.troubles }.push(trouble);
    }
}

impl Sentence {
    /// It is certain that the AI has to hear it.
    pub fn is_for_ai(&self) -> bool {
        let heard = self.0.borrow();
        heard.rest == Rest::Ai || heard.failed
    }

    /// The eye does all of it itself, as far as anybody knows by now.
    pub fn is_for_hands(&self) -> bool {
        let heard = self.0.borrow();
        heard.rest == Rest::Nothing && !heard.failed
    }

    pub fn ended_scroll(&self) -> bool {
        self.0.borrow().ended_scroll
    }

    /// Something has to be looked up before it can be understood.
    pub fn is_open(&self) -> bool {
        matches!(self.0.borrow().rest, Rest::NeedsThings | Rest::NeedsFolder(_))
    }

    /// The engine has not said yet whether it knows it.
    pub fn is_asked(&self) -> bool {
        self.0.borrow().asked.as_ref().is_some_and(|asked| asked.answer.is_none())
    }

    /// The same, or the engine has said that it can become one that it knows.
    pub fn can_be_known(&self) -> bool {
        let is_open = |asked: &Asked| asked.answer.as_ref().is_none_or(|known| known.more && !asked.is_over);
        self.0.borrow().asked.as_ref().is_some_and(is_open)
    }

    /// Nothing has been done for it, or tried.
    pub fn is_untouched(&self) -> bool {
        let heard = self.0.borrow();
        heard.done.is_empty() && heard.troubles.is_empty()
    }

    pub fn is(&self, other: &Sentence) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// What the conversation has to hear of.
#[derive(Debug, PartialEq)]
pub enum Event {
    /// For the person to hear.
    Say(String),
    /// The person pauses, and now it is certain that the AI has to hear the sentence.
    NeedsAi(String),
    /// The engine knows the sentence. What the AI has made of it is for nobody.
    IsKnown,
}

pub struct Reactions {
    hands: Box<dyn Hands>,
    reflexes: Reflexes,
    apps: Arc<Vec<String>>,
    /// When it was looked up what can be clicked.
    looked: Option<Instant>,
    /// What it does now, or has done a moment ago. Or empty.
    doing: String,
    /// The one that is being spoken.
    sentence: Sentence,
    work: VecDeque<Piece>,
    under_way: Option<UnderWay>,
    /// When it has begun to act last.
    acts_since: Option<Instant>,
    is_finding: bool,
    /// What their eyes rest on, when a camera follows them.
    looked_at: Option<Thing>,
    /// The same for the sentence that goes to the AI now, if it can be about that.
    meant: Option<Thing>,
    /// What can be used in the app in front, for the sentence that goes to the AI now, and in another one that it is about.
    list: List,
    elsewhere: List,
    /// Another round begins when what waits is not to be done any more.
    round: u64,
    scrolling: Option<Scrolling>,
    acted: Option<Instant>,
    /// Done for sentences that the AI has not heard of.
    untold: Vec<String>,
    /// What was done stays to be read until then.
    fading: Vec<(Instant, String)>,
    events: VecDeque<Event>,
    last_act: u64,
    last_look: u64,
    stays_ready: bool,
    /// How the person's own words were carried out before.
    habits: Habits,
    /// What can be used in the app in front, as it was seen last.
    seen: Option<Things>,
    /// The sentence that the AI is busy with, if something can be learnt from what it does.
    told: Option<Told>,
    /// It has finished that one, and the engine is asked what it did.
    learning: Option<(u64, String, Sentence)>,
    halted: Halted,
    last_lift: u64,
    /// What the engine is asked, or is to be asked once the work before it is done.
    questions: Vec<Asking>,
    last_question: u64,
    /// The one that it was asked for last. What the AI does since then is in its record.
    recorded: Option<Sentence>,
}

struct Told {
    text: String,
    sentence: Sentence,
    since: Instant,
    acts: Acts,
    /// It is carried out, and this is what the AI has said. It only looks in silence whether all is well.
    settled: Option<String>,
}

/// What the AI has done for a sentence.
#[derive(Clone, Copy, PartialEq)]
enum Acts {
    /// It has at most looked.
    None,
    /// Only clicks and shortcuts, which `Habits` can learn.
    ByHand,
    /// Also other steps that the engine knows.
    ByEngine,
}

/// Whether the engine knows the words that are left of a sentence.
struct Asking {
    sentence: Sentence,
    /// Its number, once it is asked, and until when the AI waits for the answer.
    sent: Option<(u64, Instant)>,
    /// They are still speaking, and it is only about the first step of these words.
    clear: Option<String>,
}

/// Whether the person has said "stop", so that no hand moves until they say something new.
#[derive(Clone, Copy, PartialEq)]
enum Halted {
    No,
    Yes,
    /// The hands have been told that they may move again, with this number.
    Lifting(u64),
    /// They have not answered. This sentence goes on all the same, and the next one tells them once more.
    Unsure,
}

/// What it is told besides the sentence.
#[derive(Default)]
enum List {
    #[default]
    None,
    /// The look with this number is waited for until then, or first the answer to which app it is.
    Awaited(u64, Instant),
    Here(Things),
}

impl List {
    fn is_awaited(&self) -> bool {
        matches!(self, List::Awaited(..))
    }

    fn is_for(&self, id: u64) -> bool {
        matches!(self, List::Awaited(look, _) if *look == id)
    }

    /// Whether this look was for it.
    fn take(&mut self, id: u64, things: &Option<Things>) -> bool {
        let is_its = self.is_for(id);
        if is_its {
            *self = things.clone().map_or(List::None, List::Here);
        }
        is_its
    }

    fn until(&self) -> Option<Instant> {
        if let List::Awaited(_, until) = self { Some(*until) } else { None }
    }

    /// The app was too slow.
    fn give_up(&mut self, now: Instant) {
        if self.until().is_some_and(|until| until <= now) {
            *self = List::None;
        }
    }
}

/// Each waits for the one before.
enum Piece {
    Do(Box<Order>),
    Find(Rest),
}

struct Order {
    reflex: Reflex,
    sentence: Sentence,
    round: u64,
    /// It is something that these words did before, and this is the step of it that is being done.
    habit: Option<(Habit, usize)>,
}

impl Order {
    fn is_by_engine(&self) -> bool {
        matches!(self.reflex.deed, Deed::Steps(_))
    }
}

/// What an answer is awaited for.
enum UnderWay {
    /// Whether the thing to be clicked is still there.
    Checking {
        look: u64,
        order: Order,
        front: Option<String>,
    },
    Acting {
        id: u64,
        order: Order,
    },
    FindingThings(u64),
    FindingFolder(String),
    /// The next step of a habit needs what is not there yet. `look` is under way, or the next one begins at `again`.
    Appearing {
        look: u64,
        again: Option<Instant>,
        until: Instant,
        order: Order,
    },
}

struct Scrolling {
    deed: Deed,
    left: u32,
    next: Option<Instant>,
    act: Option<u64>,
}

/// The words as the reflexes count them. The recogniser cannot decide how to write "okay", and that is no other word.
fn plain_words(text: &str) -> Vec<String> {
    let plain = |word: words::Word| if word.plain == "ok" { "okay".into() } else { word.plain };
    words::split(text).into_iter().map(plain).collect()
}

impl Asking {
    fn is_waited_for(&self) -> bool {
        self.clear.is_none() && self.sentence.0.borrow().asked.as_ref().is_some_and(|asked| asked.is_waited_for)
    }
}

impl Reactions {
    pub fn new(hands: Box<dyn Hands>, system: System, habits: Habits) -> Reactions {
        Reactions {
            hands,
            reflexes: Reflexes::new(system, Apps::default()),
            apps: Arc::default(),
            looked: None,
            doing: String::new(),
            sentence: Sentence::default(),
            work: VecDeque::new(),
            under_way: None,
            acts_since: None,
            is_finding: false,
            looked_at: None,
            meant: None,
            list: List::None,
            elsewhere: List::None,
            round: 0,
            scrolling: None,
            acted: None,
            untold: Vec::new(),
            fading: Vec::new(),
            events: VecDeque::new(),
            last_act: 0,
            last_look: 0,
            stays_ready: false,
            habits,
            seen: None,
            told: None,
            learning: None,
            halted: Halted::No,
            last_lift: 0,
            questions: Vec::new(),
            last_question: 0,
            recorded: None,
        }
    }

    pub fn has_learnt(&self) -> bool {
        !self.habits.is_empty() || self.hands.has_learnt()
    }

    pub fn forget_habits(&mut self) {
        self.habits.forget_all();
        self.hands.wrong(true);
    }

    pub fn doing(&self) -> &str {
        &self.doing
    }

    pub fn sentence(&self) -> &Sentence {
        &self.sentence
    }

    pub fn next_event(&mut self) -> Option<Event> {
        self.events.pop_front()
    }

    /// While the microphone is open.
    pub fn stay_ready(&mut self, on: bool) {
        if on != self.stays_ready {
            self.stays_ready = on;
            self.hands.stay_ready(on);
        }
    }

    // What the person says.

    /// Somebody begins to speak, or goes on. Nothing goes on by itself now, and what was seen before is old.
    pub fn begin(&mut self) {
        if self.scrolling.is_some() {
            self.sentence.0.borrow_mut().ended_scroll = true;
        }
        self.stop_scrolling();
        // What is only found now does not begin into their next words.
        self.sentence.0.borrow_mut().moment = Moment::Speaking;
        if self.sentence.0.borrow().text.is_empty() {
            self.hands.get_ready();
            self.see(None);
            self.reflexes.folders.clear();
        }
    }

    fn stop_scrolling(&mut self) {
        if let Some(act) = self.scrolling.take().and_then(|scrolling| scrolling.act) {
            self.hands.leave(act);
        }
    }

    pub fn hear(&mut self, text: &str, moment: Moment, now: Instant) {
        let sentence = self.sentence.clone();
        let is_same = {
            let heard = sentence.0.borrow();
            heard.moment == Moment::Pause && moment < Moment::Pause && said(&heard.text) == said(text)
        };
        // The recogniser only changes a comma or a capital, and nobody has said anything since the pause.
        if !is_same {
            self.take(&sentence, text, moment, now);
        }
    }

    /// The person had not finished this one after all, and what they say now belongs to it.
    pub fn go_on_with(&mut self, sentence: Sentence) {
        self.sentence = sentence;
    }

    /// It is an order of its own that needs no AI, as far as anybody can tell before looking at the screen.
    pub fn is_simple(&self, text: &str) -> bool {
        if Reflexes::goes_on(text) {
            return false;
        }
        let reading = self.reflexes.read(text, Moment::Over, 0, None);
        match reading.rest {
            Rest::NeedsThings | Rest::NeedsFolder(_) => true,
            Rest::Nothing if !reading.steps.is_empty() => true,
            _ => !self.habits.known(text).is_empty(),
        }
    }

    /// They have taken this one back. What was done for it already, or went wrong, is told to the AI, and what they say now is another
    /// sentence.
    pub fn take_back(&mut self, sentence: &Sentence) -> Sentence {
        let heard = &mut *sentence.0.borrow_mut();
        heard.is_taken_back = true;
        self.untold.append(&mut heard.done);
        self.untold.append(&mut heard.troubles);
        Sentence::default()
    }

    /// The ear hears a sentence once more when it is over, and "open the chats" can turn out to be "close the chats". Then what was done
    /// for the first is no part of the second, which is this new sentence. None: they order the same, whatever it is about.
    pub fn hears_another(&mut self, sentence: &Sentence, text: &str) -> Option<Sentence> {
        let is_order = |word: &&String| ["dont", "not", "never"].contains(&word.as_str()) || is_order(word);
        let words = plain_words(text);
        {
            let begun = &sentence.0.borrow().begun;
            let (before, now) = (begun.iter().find(is_order)?, words.iter().find(is_order)?);
            let is_same = |all: &&&[&str]| [before, now].iter().all(|word| all.contains(&word.as_str()));
            // "Opened the message": the name of a thing can be a word like an order.
            if begun.contains(now) || SAME.iter().any(|all| is_same(&all)) {
                return None;
            }
        }
        // What has not begun yet does not begin any more.
        sentence.0.borrow_mut().failed = true;
        Some(self.take_back(sentence))
    }

    /// The AI has begun to do something for the sentence that is being heard, so the rest of it is for the AI too.
    pub fn leave_to_ai(&mut self) {
        self.sentence.0.borrow_mut().is_question = true;
    }

    /// What comes next is another sentence.
    pub fn end(&mut self) -> Sentence {
        std::mem::take(&mut self.sentence)
    }

    /// The sentence is over, and this is all of it.
    pub fn finish(&mut self, sentence: &Sentence, text: &str, now: Instant) {
        self.take(sentence, text, Moment::Over, now);
    }

    fn take(&mut self, sentence: &Sentence, text: &str, moment: Moment, now: Instant) {
        {
            let heard = &mut *sentence.0.borrow_mut();
            let words = plain_words(text);
            heard.steady = words.iter().zip(&heard.heard).take_while(|(one, before)| one == before).count();
            // One word more or less before what is left moves it.
            let places = [0, 1, -1, 2, -2, 3, -3].into_iter().filter_map(|by| heard.read.checked_add_signed(by));
            let is_next = |at: &usize| words.get(*at..at + heard.next.len()).is_some_and(|there| there == heard.next);
            let place = places.filter(|_| !heard.next.is_empty()).find(is_next);
            heard.read = place.unwrap_or(heard.read);
            (heard.text, heard.moment, heard.heard) = (text.into(), moment, words);
        }
        if moment >= Moment::Pause && is_meant(text) {
            self.leave_wait(sentence, now);
        }
        self.advance(sentence, now);
    }

    /// A learnt order can wait up to 20 seconds for its button. They say something new meanwhile, and that does not wait with it. The
    /// AI hears that it was not done.
    fn leave_wait(&mut self, new: &Sentence, now: Instant) {
        let waits = |order: &Order| {
            let has_time = |step: &Value| step.get("within").is_some();
            !order.sentence.is(new) && matches!(&order.reflex.deed, Deed::Steps(steps) if steps.iter().any(has_time))
        };
        let Some(UnderWay::Acting { id, order }) =
            self.under_way.take_if(|it| matches!(it, UnderWay::Acting { order, .. } if waits(order)))
        else {
            return;
        };
        self.hands.leave(id);
        let mut heard = order.sentence.0.borrow_mut();
        heard.refused = true;
        // Or they have stopped it.
        if order.round == self.round {
            let trouble = format!("“{}” was not done yet when I said something else", order.reflex.doing);
            heard.regret(trouble, &mut self.untold);
        }
        self.fading.push((now, order.reflex.doing));
    }

    /// Words that were heard twice, and an order from the first word on. Whoever tells somebody something says such words too.
    fn is_clear(&self, sentence: &Sentence) -> bool {
        let heard = sentence.0.borrow();
        heard.moment == Moment::Speaking && sentence.is(&self.sentence) && is_meant(&heard.text)
    }

    /// They say the next step already, and the engine may know how the one before it is done.
    fn ask_for_clear_step(&mut self, sentence: &Sentence) {
        if !self.is_clear(sentence) {
            return;
        }
        let heard = &mut *sentence.0.borrow_mut();
        if heard.is_question || heard.is_over() || heard.steady < heard.read + 2 + BEGUN {
            return;
        }
        let words = &heard.heard[heard.read..heard.steady];
        // The engine still thinks about a pause of theirs, and that answer must not get lost, or it has said all about these words.
        let is_asked = |asked: &Asked| asked.answer.is_none() || plain_words(&asked.text) == words;
        if words == heard.asked_meanwhile || heard.asked.as_ref().is_some_and(is_asked) {
            return;
        }
        heard.asked_meanwhile = words.to_vec();
        let (left, behind) = (words::left(&heard.text, heard.read), words::left(&heard.text, heard.steady));
        let clear = Some(left[..left.len() - behind.len()].trim_end().to_string());
        self.questions.retain(|question| !question.sentence.is(sentence));
        self.questions.push(Asking { sentence: sentence.clone(), sent: None, clear });
    }

    /// The engine knows how the first step of these words is done. They are still speaking.
    fn do_clear(&mut self, sentence: &Sentence, known: Known, now: Instant) {
        if known.steps.is_empty() || !self.is_clear(sentence) {
            return;
        }
        {
            let heard = &mut *sentence.0.borrow_mut();
            let (asked, rest) = (heard.asked_meanwhile.len(), plain_words(&known.rest));
            let is_there =
                heard.heard.get(heard.read..heard.read + asked).is_some_and(|there| there == heard.asked_meanwhile);
            if !is_there || rest.len() >= asked || heard.is_over() {
                return;
            }
            heard.read += asked - rest.len();
            heard.next = rest.into_iter().take(BEGUN).collect();
            heard.last = Some(Deed::Steps(Vec::new()));
            heard.by_engine = true;
        }
        self.recorded = Some(sentence.clone());
        self.see(None);
        let (deed, doing, done) = (Deed::Steps(known.steps), known.doing, known.done);
        self.line_up(Reflex { deed, doing, done, goes_on: false, says: None }, sentence, None);
        self.advance(sentence, now);
    }

    /// Since when it does the same thing on the screen, while it does.
    pub fn acts_since(&self) -> Option<Instant> {
        self.acts_since.filter(|_| matches!(self.under_way, Some(UnderWay::Acting { .. })))
    }

    /// It does something on the screen that is not for this sentence.
    pub fn is_at(&self, besides: Option<&Sentence>) -> bool {
        let Some(UnderWay::Acting { order, .. }) = &self.under_way else { return false };
        besides.is_none_or(|sentence| !sentence.is(&order.sentence))
    }

    /// Nothing is under way or waits.
    pub fn is_settled(&self) -> bool {
        self.work.is_empty() && self.under_way.is_none()
    }

    /// Everything that can be done for a finished sentence has been done. True when the AI has to hear it too.
    pub fn needs_ai(&mut self, sentence: &Sentence) -> bool {
        let heard = sentence.0.borrow();
        if heard.failed || heard.rest != Rest::Nothing {
            return true;
        }
        self.untold.extend(heard.done.iter().chain(&heard.troubles).cloned());
        false
    }

    /// `all`: also for the tasks in the background.
    pub fn stop(&mut self, all: bool) {
        self.halt(if all { Halt::Everything } else { Halt::Talk });
        self.learns_nothing();
        self.habits.correct(None);
        self.hands.wrong(false);
        self.questions.clear();
        self.round += 1;
        self.acts_since = None;
        self.stop_scrolling();
        self.sentence = Sentence::default();
        self.doing.clear();
    }

    pub fn halt(&mut self, what: Halt) {
        if !matches!(what, Halt::Task(_)) {
            self.halted = Halted::Yes;
        }
        self.hands.halt(what);
    }

    /// The person has said something new, so the hands may move again. False until they have been told. Nobody gets the sentence
    /// before that.
    pub fn lift(&mut self) -> bool {
        if self.halted == Halted::Yes {
            self.last_lift += 1;
            self.halted = Halted::Lifting(self.last_lift);
            self.hands.lift(self.last_lift);
        }
        matches!(self.halted, Halted::No | Halted::Unsure)
    }

    /// The AI gets something else to do. What it does for the sentence before ends, and `lift` says when that has arrived. Not while
    /// the eye does something itself: that is newer, and it would end too.
    pub fn break_off(&mut self) {
        if self.is_settled() {
            self.last_lift += 1;
            self.halted = Halted::Lifting(self.last_lift);
            self.hands.break_off(self.last_lift);
        }
    }

    pub fn they_speak(&mut self) {
        self.hands.they_speak();
    }

    pub fn lifted(&mut self, id: u64, done: bool) {
        // The person may have said "stop" again in the meantime.
        if self.halted == Halted::Lifting(id) {
            self.halted = if done { Halted::No } else { Halted::Unsure };
        }
    }

    // What the AI is told.

    /// So that it does nothing twice, and knows what "undo that" means.
    pub fn note(&self, sentence: &Sentence) -> String {
        let (heard, mut note) = (sentence.0.borrow(), String::new());
        if !self.untold.is_empty() {
            let untold = self.untold.join(", ");
            note += &format!("\n(Since your last answer, done for me without you: {untold}.)");
        }
        if !heard.done.is_empty() {
            note += &format!("\n(Already done of this: {}.)", heard.done.join(", "));
        }
        if !heard.troubles.is_empty() {
            note += &format!("\n({})", heard.troubles.join(" "));
        }
        note
    }

    /// What helped before with an order like this one. Behind the note.
    pub fn hint(&self, sentence: &Sentence) -> String {
        let heard = sentence.0.borrow();
        let hint = heard.asked.as_ref().and_then(|asked| asked.answer.as_ref()?.hint.as_ref());
        hint.map_or(String::new(), |hint| format!("\n{hint}"))
    }

    pub fn told(&mut self) {
        self.untold.clear();
    }

    /// Asks what can be used in the app in front, for an AI that would otherwise have to ask first, which takes it a second or
    /// two. Only when the sentence wants something done. "Go to Chat and open Kim" is about an app that may not be in front, so
    /// that is asked at the same time. When they name none, it can be about the one in which the AI has worked last.
    pub fn begin_list(&mut self, text: &str, now: Instant) {
        (self.list, self.elsewhere) = (List::None, List::None);
        let front = self.hands.front().unwrap_or_default();
        let is_secret = keeps_passwords(&front);
        self.meant = self.looked_at.clone().filter(|_| !is_secret && words::points(text));
        if !wants_hands(text) {
            return;
        }
        let until = now + LIST_TAKES;
        self.list = if is_secret {
            List::Here(Things { app: front.clone(), ..Things::default() })
        } else {
            List::Awaited(self.look(), until)
        };
        self.know_apps();
        let named = words::named_apps(text, &self.reflexes.apps);
        if named.is_empty() {
            self.last_look += 1;
            self.hands.handled(self.last_look, USED_FOR);
            self.elsewhere = List::Awaited(self.last_look, until);
        } else if let Some(app) = named.into_iter().find(|app| is_elsewhere(app, &front)).map(String::from) {
            self.look_elsewhere(&app, until);
        }
    }

    fn look_elsewhere(&mut self, app: &str, until: Instant) {
        self.last_look += 1;
        self.hands.look_in(self.last_look, app);
        self.elsewhere = List::Awaited(self.last_look, until);
    }

    /// An answer can still come.
    pub fn is_listing(&self) -> bool {
        self.list.is_awaited() || self.elsewhere.is_awaited()
    }

    /// Empty when the sentence wants nothing done and is not about what they look at, or when the apps were slow to answer.
    pub fn take_list(&mut self) -> String {
        let meant = self.meant.take().as_ref().map(looked_at);
        let here = |list: List| if let List::Here(things) = list { Some(things) } else { None };
        let (front, elsewhere) = (here(std::mem::take(&mut self.list)), here(std::mem::take(&mut self.elsewhere)));
        let front_name = front.as_ref().map_or("", |things| things.app.as_str());
        let elsewhere = elsewhere.filter(|things| ![front_name, ""].contains(&things.app.as_str()));
        [meant, front.as_ref().and_then(listed), elsewhere.as_ref().and_then(listed_elsewhere)]
            .into_iter()
            .flatten()
            .collect()
    }

    /// The AI does something itself.
    pub fn mind_acts(&mut self, what: &str, now: Instant) {
        self.acted = Some(now);
        if is_looking(what) {
            return;
        }
        if let Some(told) = &mut self.told {
            told.settled = None;
        }
        let what = what.to_lowercase();
        let is_by_hand = |step: &str| ["clicking", "pressing keys"].contains(&step);
        let is_by_engine = |step: &str| BY_ENGINE.contains(&step) || step.starts_with("opening ");
        if !what.split(", ").all(is_by_engine) {
            // Of a command or a search nobody can tell the engine.
            self.told = None;
        } else if let Some(told) = &mut self.told {
            let is_simple = told.acts != Acts::ByEngine && what.split(", ").all(is_by_hand);
            told.acts = if is_simple { Acts::ByHand } else { Acts::ByEngine };
        }
    }

    // What the AI does is learnt.

    /// The order is carried out, and the AI has said this about it. None: it goes on with it after all.
    pub fn settles(&mut self, reply: Option<&str>) {
        if let Some(told) = &mut self.told {
            told.settled = reply.map(String::from);
        }
    }

    /// They say something new while the AI only looks, so the end of its answer may never come. It has to be learnt before the
    /// engine hears of the new sentence, which begins its record anew.
    fn learn_settled(&mut self, new: Option<&Sentence>, now: Instant) {
        let is_other = |told: &Told| new.is_none_or(|new| !new.is(&told.sentence));
        let settled = self.told.as_ref().filter(|told| is_other(told)).and_then(|told| told.settled.clone());
        if let Some(reply) = settled {
            self.answered(&reply, now);
        }
    }

    /// The AI hears the sentence now. While it still works on another one, nobody can tell what it does for which.
    pub fn asks(&mut self, text: &str, sentence: Option<&Sentence>, is_busy: bool, now: Instant) {
        self.learn_settled(sentence, now);
        let sentence = sentence.filter(|sentence| !is_busy && sentence.0.borrow().done.is_empty());
        self.told = sentence.map(|sentence| Told {
            text: text.into(),
            sentence: sentence.clone(),
            since: now,
            acts: Acts::None,
            settled: None,
        });
    }

    /// The person has said something, for the AI or not. It can also be about what the AI does at this moment.
    pub fn said(&mut self, text: &str, sentence: Option<&Sentence>, now: Instant) {
        if self.halted == Halted::Unsure {
            self.halted = Halted::Yes;
        }
        if !self.habits.hear(text, sentence, now) {
            return;
        }
        // The engine has carried out this one, which says nothing against itself.
        if !sentence.is_some_and(|sentence| sentence.0.borrow().by_engine) {
            self.hands.wrong(false);
        }
        let is_its_own = |of: &Sentence| sentence.is_some_and(|sentence| sentence.is(of));
        self.told.take_if(|told| !is_its_own(&told.sentence));
        self.learning.take_if(|(_, _, of)| !is_its_own(of));
    }

    /// It is not that simple.
    pub fn learns_nothing(&mut self) {
        (self.told, self.learning) = (None, None);
    }

    /// The AI has finished, and said this.
    pub fn answered(&mut self, reply: &str, now: Instant) {
        let Some(Told { text, sentence, since, acts, .. }) = self.told.take() else { return };
        // It asks back, or it could not do it.
        let is_done =
            !reply.trim_end().ends_with('?') && !plain(reply).iter().any(|word| REGRETS.contains(&word.as_str()));
        if !is_done {
            return;
        }
        // What was done since belongs to another sentence if the engine was asked for one.
        if acts != Acts::None && self.recorded.as_ref().is_some_and(|recorded| recorded.is(&sentence)) {
            self.hands.learn(&text, reply.trim());
        }
        if acts != Acts::ByEngine && phrase(&text).is_some() {
            self.last_look += 1;
            self.hands.handled(self.last_look, now.duration_since(since));
            self.learning = Some((self.last_look, text, sentence));
        }
    }

    pub fn handled(&mut self, id: u64, done: &[Handled], now: Instant) {
        if let Some(until) = self.elsewhere.until().filter(|_| self.elsewhere.is_for(id)) {
            self.elsewhere = List::None;
            let front = self.hands.front().unwrap_or_default();
            let last = done.iter().map(|one| one.app.as_str()).rfind(|app| !app.is_empty());
            if let Some(app) = last.filter(|app| is_elsewhere(app, &front)) {
                self.look_elsewhere(app, until);
            }
            return;
        }
        if let Some((_, text, sentence)) = self.learning.take_if(|(its, ..)| *its == id) {
            self.habits.learn(&text, done, &sentence, now);
        }
    }

    // Doing it.

    fn know_apps(&mut self) {
        let apps = self.hands.apps();
        if !Arc::ptr_eq(&apps, &self.apps) {
            self.reflexes.apps = Apps::new(&apps);
            self.apps = apps;
        }
    }

    pub fn advance(&mut self, sentence: &Sentence, now: Instant) {
        self.know_apps();
        self.reflexes.has_acted = self.acted.is_some_and(|acted| now.duration_since(acted) < ACTED_FOR);
        if self.looked.is_none_or(|looked| now.duration_since(looked) > KNOWN) {
            self.see(None);
        }
        self.reflexes.looked_at.clone_from(&self.looked_at);
        let is_clear = self.is_clear(sentence);
        loop {
            let mut heard = sentence.0.borrow_mut();
            if heard.is_question {
                heard.rest = Rest::Ai;
                break;
            }
            let reading = self.reflexes.read(&heard.text, heard.moment, heard.read, heard.last.as_ref());
            let Some(step) = reading.steps.into_iter().next() else {
                heard.rest = reading.rest;
                break;
            };
            if heard.is_over() {
                // What the person has not allowed is not tried a second time.
                heard.rest = if heard.refused { Rest::Nothing } else { Rest::Ai };
                break;
            }
            // Whoever speaks is let finish, unless they say the next step already. Else all that it takes is known in a short pause.
            let behind = heard.heard.get(step.end..heard.steady).unwrap_or_default();
            let is_link = |word: &&String| words::LINKS.contains(&word.as_str());
            let has_begun_next = is_clear && behind.iter().skip_while(is_link).count() >= BEGUN;
            if heard.moment < Moment::Pause && !has_begun_next {
                heard.rest = Rest::More;
                break;
            }
            heard.next = heard.heard.iter().skip(step.end).take(BEGUN).cloned().collect();
            heard.read = step.end;
            heard.last = Some(step.reflex.deed.clone());
            heard.rest = Rest::Nothing;
            drop(heard);
            // What comes after it happens on another screen.
            if !matches!(step.reflex.deed, Deed::Scroll(_)) {
                self.see(None);
            }
            self.line_up(step.reflex, sentence, None);
        }
        self.repeat_habit(sentence);
        if let Some(known) = self.ask_engine(sentence) {
            return self.do_known(sentence, known, now);
        }
        self.ask_for_clear_step(sentence);
        self.find(sentence);
    }

    /// Their eyes rest on this now, or on nothing that can be clicked.
    pub fn looks_at(&mut self, thing: Option<Thing>) {
        self.looked_at = thing;
    }

    /// They have clicked it with their eyes.
    pub fn press(&mut self, thing: &Thing) {
        self.line_up(Reflex::click(thing), &Sentence::default(), None);
    }

    /// It is done after everything that waits already.
    fn line_up(&mut self, reflex: Reflex, sentence: &Sentence, habit: Option<(Habit, usize)>) {
        self.stop_scrolling();
        if !reflex.doing.is_empty() {
            self.doing.clone_from(&reflex.doing);
        }
        {
            let heard = &mut *sentence.0.borrow_mut();
            if heard.begun.is_empty() {
                heard.begun.clone_from(&heard.heard);
            }
        }
        let order = Order { reflex, sentence: sentence.clone(), round: self.round, habit };
        self.work.push_back(Piece::Do(Box::new(order)));
    }

    fn see(&mut self, things: Option<Things>) {
        self.reflexes.see(things.clone());
        self.seen = things;
    }

    /// The rules have no answer. But perhaps these words did something before, and the same thing is there now.
    fn repeat_habit(&mut self, sentence: &Sentence) {
        let mut heard = sentence.0.borrow_mut();
        if heard.rest != Rest::Ai || heard.read > 0 || heard.by_engine || heard.is_over() {
            return;
        }
        let known = self.habits.known(&heard.text);
        if known.is_empty() {
            return;
        }
        let Some(things) = &self.seen else {
            heard.rest = Rest::NeedsThings;
            return;
        };
        let here = known.into_iter().rfind(|habit| habit.app == things.app);
        let first = here.and_then(|habit| habit.steps.first()).and_then(|step| deed(step, things));
        let Some((habit, deed)) = here.cloned().zip(first) else { return };
        let can_go_on = heard.moment < Moment::Over && self.habits.can_go_on(&heard.text);
        if heard.moment < Moment::Pause || can_go_on {
            heard.rest = Rest::More;
            return;
        }
        heard.read = words::split(&heard.text).len();
        heard.rest = Rest::Nothing;
        drop(heard);
        self.see(None);
        let done: Vec<String> = habit.steps.iter().map(done).collect();
        let doing = doing(&habit.steps[0]);
        let reflex = Reflex { deed, doing, done: done.join(", "), goes_on: false, says: None };
        self.line_up(reflex, sentence, Some((habit, 0)));
    }

    /// The next step of a habit, whose thing may only just be appearing.
    fn go_on_with_habit(&mut self, mut order: Order, now: Instant) {
        let Some((habit, at)) = &mut order.habit else { return };
        *at += 1;
        let step = &habit.steps[*at];
        order.reflex.doing = doing(step);
        self.doing.clone_from(&order.reflex.doing);
        if step.key.is_some() {
            if let Some(deed) = deed(step, &Things::default()) {
                order.reflex.deed = deed;
            }
            return self.carry_out(order, now);
        }
        let look = self.look();
        self.under_way = Some(UnderWay::Appearing { look, again: None, until: now + APPEARS_WITHIN, order });
    }

    fn appeared(&mut self, mut order: Order, until: Instant, things: Option<Things>, now: Instant) {
        if !self.is_wanted(&order) {
            return self.unshow(&order.reflex.doing);
        }
        let Some((habit, at)) = &order.habit else { return };
        let things = things.filter(|things| things.app == habit.app);
        if let Some(deed) = things.and_then(|things| deed(&habit.steps[*at], &things)) {
            order.reflex.deed = deed;
            let front = self.hands.front();
            self.act(order, front, now);
        } else if now < until {
            self.under_way = Some(UnderWay::Appearing { look: 0, again: Some(now + LOOK_AGAIN), until, order });
        } else {
            self.habits.forget(&habit.clone());
            self.ended(order, Outcome::Failed("it is not there".into()), now);
        }
    }

    /// The habits have no answer either. The engine may know the words that are left, and this is what it has said, once they
    /// are to be carried out.
    fn ask_engine(&mut self, sentence: &Sentence) -> Option<Known> {
        let heard = &mut *sentence.0.borrow_mut();
        if heard.rest != Rest::Ai || heard.is_question || heard.is_over() {
            return None;
        }
        let left = words::left(&heard.text, heard.read);
        let is_over = heard.moment == Moment::Over;
        match heard.asked.as_mut().filter(|asked| said(&asked.text) == said(left)) {
            Some(Asked { answer: None, is_waited_for, .. }) => {
                if *is_waited_for {
                    heard.rest = Rest::NeedsEngine;
                }
                return None;
            }
            // Now that it is over, it can be one after all.
            Some(Asked { answer: Some(known), is_over: false, .. }) if known.more => {
                if !is_over {
                    heard.rest = Rest::More;
                    return None;
                }
            }
            Some(Asked { answer: Some(known), .. }) if known.steps.is_empty() => return None,
            // Whoever speaks is let finish, and "open the folder with the" is not finished, whatever has that name.
            Some(_) if !is_over && (heard.moment < Moment::Pause || Ending::of(&heard.text) == Ending::Hanging) => {
                heard.rest = Rest::More;
                return None;
            }
            Some(asked) => return asked.answer.take(),
            None => {}
        }
        if heard.moment < Moment::Pause || left.is_empty() {
            return None;
        }
        heard.asked = Some(Asked { text: left.into(), is_over, is_waited_for: true, answer: None });
        heard.rest = Rest::NeedsEngine;
        self.questions.retain(|question| !question.sentence.is(sentence));
        self.questions.push(Asking { sentence: sentence.clone(), sent: None, clear: None });
        None
    }

    /// The engine has said how the words that are left are carried out, or the first of them.
    fn do_known(&mut self, sentence: &Sentence, known: Known, now: Instant) {
        {
            let heard = &mut *sentence.0.borrow_mut();
            let (all, rest) = (words::split(&heard.text), words::split(&known.rest));
            let is_tail = all.iter().rev().zip(rest.iter().rev()).all(|(one, other)| one.plain == other.plain);
            let read = all.len().saturating_sub(rest.len());
            if is_tail && read > heard.read {
                heard.read = read;
            } else {
                heard.is_question = true;
            }
            heard.last = Some(Deed::Steps(Vec::new()));
            heard.by_engine = true;
            // It does not know what is left now.
            let text = words::left(&heard.text, heard.read).into();
            let answer = Some(Known { hint: known.hint, ..Known::default() });
            heard.asked = (!known.again).then_some(Asked { text, is_over: true, is_waited_for: false, answer });
        }
        // What comes after it happens on another screen.
        self.see(None);
        let (deed, doing, done) = (Deed::Steps(known.steps), known.doing, known.done);
        self.line_up(Reflex { deed, doing, done, goes_on: false, says: None }, sentence, None);
        self.events.push_back(Event::IsKnown);
        // The rules may know the rest.
        self.advance(sentence, now);
    }

    /// The steps before it are done, so that the right app is in front.
    fn send_questions(&mut self, now: Instant) {
        let new = self.questions.iter().find(|question| question.sent.is_none()).map(|one| one.sentence.clone());
        let Some(new) = new else { return };
        self.learn_settled(Some(&new), now);
        let front = self.hands.front();
        for question in self.questions.iter_mut().filter(|question| question.sent.is_none()) {
            let mut heard = question.sentence.0.borrow_mut();
            // A step before it did not work, so the AI has to go on from there.
            let is_for_nobody = heard.is_over();
            if let Some(clear) = question.clear.as_ref().filter(|_| !is_for_nobody) {
                self.last_question += 1;
                self.hands.clear_step(self.last_question, clear, front.as_deref());
                question.sent = Some((self.last_question, now + KNOWING_TAKES));
                continue;
            }
            let Some(asked) = heard.asked.as_mut() else { continue };
            if is_for_nobody {
                asked.answer = Some(Known::default());
                continue;
            }
            self.last_question += 1;
            self.hands.order(self.last_question, &asked.text, front.as_deref(), asked.is_over);
            question.sent = Some((self.last_question, now + KNOWING_TAKES));
            self.recorded = Some(question.sentence.clone());
        }
        self.questions.retain(|question| question.sent.is_some());
    }

    pub fn knows(&mut self, id: u64, known: Known, now: Instant) {
        let is_it = |question: &Asking| question.sent.is_some_and(|(its, _)| its == id);
        let Some(at) = self.questions.iter().position(is_it) else { return };
        let Asking { sentence, clear, .. } = self.questions.remove(at);
        if clear.is_some() {
            return self.do_clear(&sentence, known, now);
        }
        if let Some(asked) = &mut sentence.0.borrow_mut().asked {
            asked.answer = Some(known);
        }
        self.know(&sentence, now);
    }

    /// It is known now whether the AI has to hear it, or it waits no longer for that.
    fn know(&mut self, sentence: &Sentence, now: Instant) {
        let before = {
            let heard = sentence.0.borrow();
            // It was not for Eyeline after all, or they have taken it back.
            if !sentence.is(&self.sentence) && heard.moment != Moment::Over {
                return;
            }
            (heard.rest == Rest::NeedsEngine, heard.by_engine)
        };
        self.advance(sentence, now);
        let heard = sentence.0.borrow();
        let is_new = before.0 || before.1 != heard.by_engine;
        if is_new && heard.moment == Moment::Pause && heard.rest == Rest::Ai {
            self.events.push_back(Event::NeedsAi(heard.text.clone()));
        }
    }

    /// Looks up what it takes to understand the sentence. Only then, since that costs the app in front some work.
    fn find(&mut self, sentence: &Sentence) {
        if !self.is_finding && sentence.is_open() && !sentence.0.borrow().is_over() {
            self.is_finding = true;
            self.work.push_back(Piece::Find(sentence.0.borrow().rest.clone()));
        }
    }

    /// Begins with what waits, up to the next thing that takes time.
    pub fn go_on(&mut self, now: Instant) {
        while self.under_way.is_none() {
            if matches!(self.work.front(), Some(Piece::Do(order)) if self.is_wanted(order)) && !self.lift() {
                return;
            }
            match self.work.pop_front() {
                Some(Piece::Do(order)) if self.is_wanted(&order) => self.carry_out(*order, now),
                Some(Piece::Do(order)) => self.unshow(&order.reflex.doing),
                Some(Piece::Find(Rest::NeedsFolder(name))) => {
                    self.hands.folders(&name);
                    self.under_way = Some(UnderWay::FindingFolder(name));
                }
                Some(Piece::Find(_)) => self.under_way = Some(UnderWay::FindingThings(self.look())),
                None => return self.send_questions(now),
            }
        }
    }

    fn is_wanted(&self, order: &Order) -> bool {
        order.round == self.round && !order.sentence.0.borrow().is_over()
    }

    fn carry_out(&mut self, order: Order, now: Instant) {
        let front = self.hands.front();
        let deed = &order.reflex.deed;
        if matches!(deed, Deed::OpenApp(_) | Deed::OpenFolder(_)) {
            return self.act(order, None, now);
        }
        let name = front.as_deref().unwrap_or_default();
        if keeps_passwords(name) && !opens(deed) {
            return self.ended(order, Outcome::Failed("the eye leaves password apps alone".into()), now);
        }
        if self.is_harmful(deed, name) {
            return self.ended(order, Outcome::Failed("in a terminal these keys mean something else".into()), now);
        }
        let is_old = self.looked.is_none_or(|looked| now.duration_since(looked) > FRESH);
        if matches!(deed, Deed::Click(_)) && is_old {
            self.under_way = Some(UnderWay::Checking { look: self.look(), order, front });
        } else {
            self.act(order, front, now);
        }
    }

    fn is_harmful(&self, deed: &Deed, front: &str) -> bool {
        let is_key = |key: &str, held: &[String], app: &str| self.reflexes.system.is_harmful(key, held, app);
        match deed {
            Deed::Key { key, held } => is_key(key, held, front),
            Deed::Steps(steps) => steps.iter().filter(|step| step["type"] == "key").any(|step| {
                let held = step["modifiers"].as_array().into_iter().flatten().filter_map(Value::as_str);
                let held: Vec<String> = held.map(String::from).collect();
                // After a step that opens something, another app is in front.
                let app = step["app"].as_str().or((!opens(deed)).then_some(front));
                app.is_some_and(|app| is_key(step["key"].as_str().unwrap_or_default(), &held, app))
            }),
            _ => false,
        }
    }

    fn look(&mut self) -> u64 {
        self.last_look += 1;
        self.hands.look(self.last_look);
        self.last_look
    }

    fn act(&mut self, order: Order, front: Option<String>, now: Instant) {
        self.acts_since = Some(now);
        self.last_act += 1;
        self.hands.act(self.last_act, &order.reflex.deed, front.as_deref());
        self.under_way = Some(UnderWay::Acting { id: self.last_act, order });
    }

    /// What can be clicked, or None when that cannot be known.
    pub fn saw(&mut self, id: u64, things: Option<Things>, now: Instant) {
        if self.list.take(id, &things) || self.elsewhere.take(id, &things) {
            return;
        }
        match self.under_way.take() {
            Some(UnderWay::FindingThings(look)) if look == id => {
                // Without an answer nothing on the screen has a name, and the AI has to look for itself.
                self.see(Some(things.unwrap_or_default()));
                self.looked = Some(now);
                self.found(now);
            }
            Some(UnderWay::Checking { look, mut order, front }) if look == id => {
                // The person may have said "stop" in the meantime.
                if !self.is_wanted(&order) {
                    return self.unshow(&order.reflex.doing);
                }
                let Deed::Click(thing) = &mut order.reflex.deed else { return };
                let same = |now: &Thing| now.id == thing.id && now.label == thing.label && now.role == thing.role;
                let still_there = things.unwrap_or_default().elements.into_iter().find(same);
                if let Some(there) = still_there.filter(|there| there.enabled) {
                    // It may have moved.
                    *thing = there;
                    self.act(order, front, now);
                } else {
                    let reason = format!("“{}” is not there any more", thing.label);
                    self.ended(order, Outcome::Failed(reason), now);
                }
            }
            Some(UnderWay::Appearing { look, again: None, until, order }) if look == id => {
                self.appeared(order, until, things, now);
            }
            other => self.under_way = other,
        }
    }

    pub fn found_folders(&mut self, folders: Vec<Folder>, now: Instant) {
        match self.under_way.take() {
            Some(UnderWay::FindingFolder(name)) => {
                self.reflexes.folders.insert(name, folders);
                self.found(now);
            }
            other => self.under_way = other,
        }
    }

    fn found(&mut self, now: Instant) {
        self.is_finding = false;
        let sentence = self.sentence.clone();
        if !sentence.is_open() {
            return;
        }
        self.advance(&sentence, now);
        let heard = sentence.0.borrow();
        if heard.moment == Moment::Pause && (heard.rest == Rest::Ai || heard.failed) {
            self.events.push_back(Event::NeedsAi(heard.text.clone()));
        }
    }

    pub fn acted(&mut self, id: u64, outcome: Outcome, now: Instant) {
        match self.under_way.take() {
            Some(UnderWay::Acting { id: its, order }) if its == id => return self.ended(order, outcome, now),
            other => self.under_way = other,
        }
        if let Some(scrolling) = self.scrolling.as_mut().filter(|scrolling| scrolling.act == Some(id)) {
            scrolling.act = None;
            scrolling.left -= 1;
            scrolling.next = (outcome == Outcome::Done && scrolling.left > 0).then(|| now + SCROLL_EVERY);
        }
    }

    fn ended(&mut self, order: Order, outcome: Outcome, now: Instant) {
        // Where nothing was to be done, nothing can have gone wrong.
        let outcome = if order.reflex.done.is_empty() { Outcome::Done } else { outcome };
        if let Some((habit, at)) = &order.habit {
            let is_last = at + 1 == habit.steps.len();
            if outcome == Outcome::Done && !is_last {
                // The person may have said "stop" in the meantime.
                return if self.is_wanted(&order) {
                    self.go_on_with_habit(order, now)
                } else {
                    self.unshow(&order.reflex.doing)
                };
            }
            if outcome == Outcome::Done {
                self.habits.used(habit, &order.sentence, now);
            } else {
                // The AI goes on from here.
                order.sentence.0.borrow_mut().done.extend(habit.steps[..*at].iter().map(done));
            }
        }
        // What does not work is not to be done alone again. The AI goes on from here.
        if order.is_by_engine() && order.round == self.round && matches!(outcome, Outcome::Failed(_)) {
            self.hands.wrong(false);
        }
        let Order { reflex, sentence, round, .. } = order;
        let mut heard = sentence.0.borrow_mut();
        match outcome {
            Outcome::Done => {
                self.acted = Some(now);
                let done = if heard.is_taken_back { &mut self.untold } else { &mut heard.done };
                done.extend(Some(reflex.done).filter(|done| !done.is_empty()));
                self.events.extend(reflex.says.map(Event::Say));
                self.reflexes.last_scroll = if let Deed::Scroll(steps) = reflex.deed { steps } else { 0 };
                if reflex.goes_on && round == self.round {
                    let next = Some(now + SCROLL_EVERY);
                    self.scrolling = Some(Scrolling { deed: reflex.deed, left: MOST_SCROLLS, next, act: None });
                }
            }
            Outcome::Refused(reason) => {
                heard.refused = true;
                let trouble = format!("{} was not possible, and I know why: {reason}", reflex.doing);
                heard.regret(trouble, &mut self.untold);
                self.events.push_back(Event::Say(reason));
            }
            Outcome::Failed(reason) => {
                heard.failed = true;
                let trouble = format!("{} did not work: {reason}", reflex.doing);
                heard.regret(trouble, &mut self.untold);
                let is_spoken = heard.by_engine && heard.moment == Moment::Pause && sentence.is(&self.sentence);
                if is_spoken && round == self.round {
                    self.events.push_back(Event::NeedsAi(heard.text.clone()));
                }
            }
        }
        self.fading.push((now + SHOWN_FOR, reflex.doing));
    }

    fn unshow(&mut self, doing: &str) {
        if self.doing == doing {
            self.doing.clear();
        }
    }

    // The clock.

    pub fn next_wake(&self) -> Option<Instant> {
        let scroll = self.scrolling.as_ref().and_then(|scrolling| scrolling.next);
        let list = self.list.until().into_iter().chain(self.elsewhere.until());
        let appears = if let Some(UnderWay::Appearing { again, .. }) = self.under_way { again } else { None };
        let habits = self.habits.next_wake();
        let known =
            self.questions.iter().filter(|question| question.is_waited_for()).filter_map(|question| question.sent);
        let known = known.map(|(_, until)| until);
        self.fading.iter().map(|(at, _)| *at).chain(scroll).chain(list).chain(appears).chain(habits).chain(known).min()
    }

    pub fn tick(&mut self, now: Instant) {
        self.habits.settle(now);
        let is_late =
            |question: &&Asking| question.sent.is_some_and(|(_, until)| until <= now) && question.is_waited_for();
        let late: Vec<Sentence> = self.questions.iter().filter(is_late).map(|one| one.sentence.clone()).collect();
        for sentence in late {
            if let Some(asked) = &mut sentence.0.borrow_mut().asked {
                asked.is_waited_for = false;
            }
            self.know(&sentence, now);
        }
        if matches!(self.under_way, Some(UnderWay::Appearing { again: Some(at), .. }) if at <= now) {
            let look = self.look();
            if let Some(UnderWay::Appearing { look: its, again, .. }) = &mut self.under_way {
                (*its, *again) = (look, None);
            }
        }
        while let Some(due) = self.fading.iter().position(|(at, _)| *at <= now) {
            let (_, doing) = self.fading.remove(due);
            self.unshow(&doing);
        }
        self.list.give_up(now);
        self.elsewhere.give_up(now);
        if let Some(scrolling) = &mut self.scrolling
            && scrolling.next.is_some_and(|next| next <= now)
        {
            let front = self.hands.front();
            self.last_act += 1;
            (scrolling.next, scrolling.act) = (None, Some(self.last_act));
            self.hands.act(self.last_act, &scrolling.deed, front.as_deref());
        }
    }
}

/// It begins with something new, so it does not matter what is in front.
fn opens(deed: &Deed) -> bool {
    let Deed::Steps(steps) = deed else { return false };
    steps.first().is_some_and(|step| step["type"] == "open" || step["type"] == "open_app")
}

/// The AI does nothing that anybody could see.
pub fn is_looking(what: &str) -> bool {
    LOOKING.contains(&what)
}

fn deed(step: &Step, things: &Things) -> Option<Deed> {
    match &step.key {
        Some(key) => Some(Deed::Key { key: key.clone(), held: step.held.clone().unwrap_or_default() }),
        None => habits::thing(step, things).cloned().map(Deed::Click),
    }
}

/// For the person: "Clicking Dark".
fn doing(step: &Step) -> String {
    step.label.as_deref().map_or("Pressing keys".into(), |label| format!("Clicking {}", shortened(label)))
}

/// For the AI: "clicked “Dark”".
fn done(step: &Step) -> String {
    let keys = || step.held.iter().flatten().chain(&step.key).cloned().collect::<Vec<_>>().join("+");
    step.label
        .as_deref()
        .map_or_else(|| format!("pressed {}", keys()), |label| format!("clicked “{}”", shortened(label)))
}

fn shortened(label: &str) -> String {
    if label.chars().count() > 40 { label.chars().take(38).chain(['…']).collect() } else { label.into() }
}

/// One line for each: a new one could look like something that the eye says.
fn one_line(thing: &Thing) -> String {
    let label = thing.label.split_whitespace().collect::<Vec<_>>().join(" ");
    let label: String = label.chars().take(50).collect();
    format!("{} {} \"{label}\"", thing.id, thing.role)
}

/// "What is this?" means what they look at.
fn looked_at(thing: &Thing) -> String {
    format!(
        "\n(\"This\" may be what their eyes rest on, as far as a webcam can tell: {}, at {}, {}.)",
        one_line(thing),
        thing.x.round(),
        thing.y.round()
    )
}

/// For the AI to read, or None when there is nothing to use.
fn listed(things: &Things) -> Option<String> {
    if keeps_passwords(&things.app) {
        // It begins like the list, and so the minds see that the sentence needs no picture either.
        let left_out = "\n(What act can use now in the app in front is left out: that app keeps passwords.)";
        return Some(left_out.into());
    }
    let usable =
        things.elements.iter().filter(|thing| thing.enabled && (thing.focused || !thing.label.trim().is_empty()));
    let one = |thing: &Thing| one_line(thing) + if thing.focused { ", focused" } else { "" };
    let all: Vec<String> = usable.take(MOST_LISTED).map(one).collect();
    (!all.is_empty()).then(|| {
        format!(
            "\n(What act can use now in the app in front, app \"{}\", by the number to give as element: {}. So do not call \
             elements first; name the app too.)",
            things.app,
            all.join(" | ")
        )
    })
}

/// The same for the one that is not in front.
fn listed_elsewhere(things: &Things) -> Option<String> {
    if keeps_passwords(&things.app) {
        return None;
    }
    let usable = things.elements.iter().filter(|thing| thing.enabled && !thing.label.trim().is_empty());
    let all: Vec<String> = usable.take(MOST_ELSEWHERE).map(one_line).collect();
    let (app, all) = (&things.app, all.join(" | "));
    // The engine looks for a number in the app in front when no other is named.
    (!all.is_empty()).then(|| format!("\n(And in {app}, which is not in front: {all}. With these name app \"{app}\".)"))
}

/// `front`: as the system calls it, such as "com.apple.mail" or "chrome".
fn is_one_app(front: &str, name: &str) -> bool {
    let [front, name] = [front, name].map(|name| plain(name).concat());
    !front.is_empty() && (front.contains(&name) || name.contains(&front))
}

/// Its list is worth a look. `app`: as the person or the engine calls it.
fn is_elsewhere(app: &str, front: &str) -> bool {
    !is_one_app(front, app) && !keeps_passwords(app)
}

fn keeps_passwords(app: &str) -> bool {
    is_for_passwords(app) || habits::is_vault(app)
}

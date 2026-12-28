//! Joins the parts: what is heard goes to the AI together with the screen, its answer goes to the voice, and the eye shows
//! where things stand.

use crate::aside;
use crate::draft::Draft;
use crate::driving::{Driving, may_be_driving, nothing_new, wants_again};
use crate::ending::{Ending, needs_no_care};
use crate::habits::Habits;
use crate::hands::{Folder, Halt, Handled, Hands, Known, Outcome, Screen, Sight, Thing, Things};
use crate::reactions::{Event, Reactions, Sentence, is_looking};
use crate::reflexes::Moment;
use crate::sentences::Sentences;
use crate::state::{BarState, Mode, Question};
use crate::system::System;
use crate::usage::{Clock, Usage};
use crate::words::{
    agreement, asks_whether_it_is_there, asks_whether_it_works, can_end, is_echo, may_ask_whether_it_works, means_stop,
    means_stop_all, takes_name, words,
};
use parts::{Ears, Heard, Mind, Order, Saving, SignIn, THINKING, Thought, Voice, calls_by_name, known, shown};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// What the AI answers when the words were not meant for it.
const NOTHING: &str = "(nothing)";
/// And when they told it in their own way that they talk to somebody else for a while.
const ASIDE: &str = "(aside)";
/// While it saves the plan: so many sentences in a row that were not meant for it cost something, or else a film would use up all of
/// it. After the first number only what sounds like an order is sent, after the second nothing without its name.
const STRAYS_AT_FIRST: u32 = 4;
const STRAYS_AT_MOST: u32 = 10;
/// The small models answer nearly everything that friends say to each other, and with this they leave out two of three. ChatGPT's
/// still answered all of 34 real orders and questions then, and Claude's most of them.
const PERHAPS: &str = "\n(This does not sound like an order. Perhaps it was said to a friend in the room, or in a film. Answer it only if \
    it is what one asks an assistant on a computer: about this screen, about its work, or something to know, such as a fact or the \
    weather. To small talk and all else your whole answer is (nothing).)";
/// For so long after an order the next sentence is most likely for it too, and the AI does not hear any doubt: with it on every such
/// sentence, Claude's small model did two orders of 43 less.
const STAYS_NEAR: Duration = Duration::from_secs(60);
/// When nobody has spoken for so long, the film is over.
const QUIET_AFTER: Duration = Duration::from_secs(600);
/// Whoever says the same order again after this long is only waiting for it.
const REPEATS_AFTER: Duration = Duration::from_secs(5);
/// So long nothing is heard or seen of an order before it says that it takes a moment.
const TELLS_AFTER: Duration = Duration::from_secs(8);
/// After so many seconds of thinking it shows how long it has been at it.
const COUNTS_AFTER: u64 = 3;
/// So long one step may take before they hear that it goes on, and so often they hear it that soon. After that it is once a minute, since a
/// command can take an hour.
const STILL_AFTER: Duration = Duration::from_secs(9);
const MOST_SIGNS: u32 = 3;
const RARELY: Duration = Duration::from_secs(60);
/// Codex says what the person pays for up to a second after it is there. For so long the first sentence of somebody whose plan nobody
/// knows yet waits for that, so that it goes to the right model.
const ACCOUNT_TAKES: Duration = Duration::from_secs(2);
/// So long the eye shows that it was not sure, and so long after that it does not show it again.
const UNSURE_FOR: Duration = Duration::from_secs(3);
const UNSURE_AGAIN_AFTER: Duration = Duration::from_secs(30);
/// It asked something back while they do. For so long an answer needs no name.
const ANSWERS_WITHIN: Duration = Duration::from_secs(12);
const NEEDS_OK: &str = "I need your OK for this.";
const HERE: &str = "I'm here.";
const STILL: &str = "Still on it.";
/// Whoever says "come on" again so soon knows that it is at it.
const SIGNS_APART: Duration = Duration::from_secs(10);
/// It has thought for half a minute, but never longer. When so long nothing has come from it, its program may hang, and "come on" is no
/// longer kept from it: a new message ends what it is at.
const SILENT_FOR: Duration = Duration::from_secs(60);
/// And when nobody says anything either, it lets the AI go on by itself after so long, once for each order.
const HANGS_AFTER: Duration = Duration::from_secs(90);
/// So long after a pause behind "Hello?" it answers. The ear waits longer than that before it calls the sentence over.
const ANSWERS_CALL_AFTER: Duration = Duration::from_millis(300);
/// So long after the beginning of a pause what the AI has ready and does no harm is done, although they may go on: behind words that lack
/// nothing, and behind others. The pause has a quarter of a second behind it by then.
const LACKS_NOTHING: Duration = Duration::from_millis(350);
const COULD_BE_ALL: Duration = Duration::from_millis(750);
/// No ear waits longer for the rest of a sentence.
const QUIET_AT_MOST: Duration = Duration::from_secs(3);
const APPROVE: &str = "Approve it on the page in your browser. Then I go on by myself.";
const KNOWS_VOICE: &str = "I know your voice now and listen only to you. You can switch that off in my menu.";
/// The AI hears it with the word that did it.
const STOPPED: &str = "\n(All that went on in the background has just been stopped.)";
/// From the first sound of a sentence to its first words. Words that come sooner after the voice can be the voice.
const HEARING_TAKES: Duration = Duration::from_secs(1);
const QUESTION_IS_NEW_FOR: Duration = Duration::from_millis(700);
/// So often one sentence may be sent before it has ended. Somebody who looks for words pauses many times.
const MOST_DRAFTS: u32 = 2;
/// Each time something has been looked up for a sentence, it can need one more look.
const MOST_LOOKS: u32 = 6;
/// An AI that has been interrupted says so at once. After this long, what comes is no longer taken for the old answer.
const INTERRUPTING_TAKES: Duration = Duration::from_secs(2);
/// The voice waits no longer than this for whoever speaks, or for the AI to say whether it was meant.
const LONGEST_PAUSE: Duration = Duration::from_secs(9);
/// A film or other people go on. For so long only "stop" and its name pause the voice again.
const HEEDLESS_FOR: Duration = Duration::from_secs(45);
/// Somebody who goes on so soon after a sentence had not finished it.
const GOES_ON_WITHIN: Duration = Duration::from_secs(4);
/// So often it goes on. A film never ends, and the AI has to get the chance to say that it is one.
const MOST_JOINS: u32 = 3;
/// The end of an answer can be on its way when the next sentence goes out. No answer to that ends so soon.
const LATE_END_TAKES: Duration = Duration::from_millis(300);
/// So often the engine hears that they still speak, and so long after each time it takes them to do so, see `src/changes.rs`.
const SPEAKS_AGAIN: Duration = Duration::from_millis(500);
const SPEAKS: Duration = Duration::from_secs(1);
/// The round of a letter that nobody is to get any more.
const NEVER: u64 = u64::MAX;
/// So long a sentence waits for the end of the old answer.
const OLD_ANSWER_TAKES: Duration = Duration::from_secs(2);

/// All that can happen, from wherever it comes.
#[derive(Clone, Debug, PartialEq)]
pub enum News {
    /// The program is ready. Nothing goes on before that.
    Begin,
    Heard(Heard),
    /// The voice has said everything.
    Silence,
    Thought(Thought),
    /// The answer to `Screen::look`.
    Seen(Sight),
    /// The answer to `Hands::look`. None: it cannot be known.
    Things {
        id: u64,
        things: Option<Things>,
    },
    /// The answer to `Hands::folders`.
    Folders(Vec<Folder>),
    /// The answer to `Hands::act`.
    Acted {
        id: u64,
        outcome: Outcome,
    },
    /// The answer to `Hands::order`.
    Known {
        id: u64,
        known: Known,
    },
    /// The answer to `Hands::handled`. Empty also when nobody knows.
    Handled {
        id: u64,
        done: Vec<Handled>,
    },
    /// The answer to `Hands::lift`. False when nobody can say whether the hands move again.
    Lifted {
        id: u64,
        done: bool,
    },
    /// It is time for what `next_wake` announced.
    Clock,
    ToggleMicrophone,
    /// Typed instead of spoken.
    Send(String),
    /// A click on Allow or Deny.
    Answer {
        id: String,
        allow: bool,
    },
    /// The person's switch "Work without asking".
    WorksAlone(bool),
    /// The person's choice "Save usage". None when Eyeline knows no small model of this AI.
    Saving(Option<Saving>),
    /// From now on listen only to its name, or to everything again.
    Aside(bool),
    /// Another program has begun to listen to the microphone too, or the last of them has ended.
    OthersListen(bool),
    /// The person's switch "Only my voice", the other way round.
    HearsAnybody(bool),
    /// What their eyes rest on now, when a camera follows them. "Click this" and "what is this" mean that.
    LooksAt(Option<Thing>),
    /// They have clicked it with their eyes.
    Press(Thing),
    /// Stop speaking and stop what the AI does now.
    Stop,
    /// End this task in the background, and let everything else go on.
    StopTask(String),
    /// Forget how the person's own words were carried out.
    ForgetHabits,
    /// Start the AI again after a problem.
    Retry,
    /// Open the page of the AI where the person signs in, and go on when they have.
    SignIn,
    CancelSignIn,
    Quit,
}

/// Who the conversation works with. Dropping the mind ends its program.
pub struct Parts {
    pub ears: Box<dyn Ears>,
    pub voice: Box<dyn Voice>,
    pub mind: Box<dyn Mind>,
    pub screen: Box<dyn Screen>,
    /// Without them, everything goes to the AI.
    pub hands: Option<Box<dyn Hands>>,
    /// The file in which it keeps how the person's own words were carried out. Without one it forgets them when it ends.
    pub habits: Option<PathBuf>,
    /// The file for how much they have used it.
    pub usage: Option<PathBuf>,
}

/// It has no thread and no clock of its own. It moves only in `handle`, and what it wants done goes out through its `Parts`,
/// none of which it waits for.
pub struct Conversation {
    state: BarState,
    /// What the windows know: all of `state` but the level.
    shown: BarState,
    changes: u64,
    is_over: bool,
    now: Instant,

    ears: Box<dyn Ears>,
    voice: Box<dyn Voice>,
    mind: Box<dyn Mind>,
    screen: Box<dyn Screen>,
    /// Does simple commands without the AI.
    reactions: Option<Reactions>,

    // The AI.
    awake: bool,
    /// Its program has told what the person pays for, or that it does not know. Until then, and at most until this time, a sentence
    /// waits.
    knows_account: bool,
    account_until: Option<Instant>,
    /// It has failed, and must be started again before it hears anything.
    is_down: bool,
    answering: bool,
    /// It answers what they have said. Else something in the background has ended.
    was_asked: bool,
    /// The next piece begins a new answer.
    new_answer: bool,
    sentences: Sentences,
    /// The beginning of an answer that may turn out to be `NOTHING`.
    held: String,
    questions: Vec<Question>,
    /// What the AI does now, or empty.
    doing: String,
    /// When that began. And the step of which they have heard that it goes on, by the time when it began, and how often.
    step_since: Instant,
    /// What it is thinking about, in a few words, and since when it has been thinking.
    thinks: String,
    thinks_since: Option<Instant>,
    signs: (Instant, u32),
    /// When they have last heard that it is at it.
    signed: Option<Instant>,
    /// When something has last come from the AI.
    lived: Instant,
    /// That step is over, or was for the sentence before. The eye only shows that it thinks.
    is_past: bool,
    /// It has done something since it was told the last sentence.
    has_worked: bool,
    /// The order is carried out, and the person has been told. The AI only looks in silence whether all is well.
    is_settled: bool,
    /// When a new sentence went out while it still looked, until something comes of that one.
    left_looking: Option<Instant>,
    /// So many interrupted answers have not ended yet, the last of them interrupted at this time. What still comes of them
    /// is not for anybody.
    ending: Option<(u32, Instant)>,
    /// So many `Order::Hold`s have no answer yet.
    holds_asked: u32,

    // Messages on their way to it.
    /// They leave in the order in which they were said, though each waits for its picture.
    letters: VecDeque<Letter>,
    waiting: u32,
    /// Another round begins when what waits is not to be sent any more.
    round: u64,
    /// What the person said last, until it has been answered.
    unanswered: Option<(String, Option<Sentence>)>,
    at_work: Option<AtWork>,
    /// The sentence that is being spoken, when the AI has it already.
    draft: Option<Draft>,
    drafts: u32,
    /// Why the last picture could not be taken.
    blind: Option<String>,

    // The microphone.
    wants_ears: bool,
    /// The person's switch: every voice counts, also when the ears know theirs.
    hears_anybody: bool,
    /// What was wrong when the person tried again. They know it, and need not read it twice.
    told: Option<String>,
    /// The person is in the middle of a sentence.
    hearing: bool,
    /// When somebody began to speak whose first words are not known yet. Or it was a noise.
    began: Option<Instant>,
    /// The sentence that is being heard began while the voice spoke. None between two sentences.
    began_in_voice: Option<bool>,
    /// It has paused the voice.
    cut_voice: bool,
    /// They pause.
    quiet: Option<Quiet>,
    /// The AI has begun to do something for these first words of the sentence that is being heard.
    begun: Option<String>,
    /// They have only called it so far, and pause.
    call: Option<Call>,

    // Whoever speaks is let finish.
    /// The sentence that the AI has got last, when it had nothing else to do.
    last_spoken: Option<Spoken>,
    /// Something has come of it.
    has_acted: bool,
    /// They had not finished it after all. What they say now belongs to it.
    unfinished: Option<Spoken>,
    joins: u32,
    /// What they say now could belong to it as well, but so far it sounds like "hurry up", and that must not end the work.
    may_join: bool,
    /// The person speaks while the AI works, and its hands wait.
    hands_wait: bool,
    /// When the engine has heard last that they speak.
    spoke_at: Option<Instant>,
    /// They have said "stop" in the sentence that is being heard, and this has stopped already.
    stopped: Stopped,

    // The voice.
    talking: bool,
    stopped_talking: Option<Instant>,
    /// What it was given since it was last silent.
    voiced: Vec<String>,
    /// Came while the person was speaking. It is said after them.
    late: Vec<String>,
    /// It is the answer to the sentence before.
    is_late_old: bool,
    /// The person spoke over the answer: the rest of it is only shown.
    hushed: bool,
    /// Since when the voice is silent in the middle of a sentence, because somebody speaks.
    paused: Option<Instant>,
    /// When it became clear that what paused it was not for it.
    heedless: Option<Instant>,
    /// The voice has not said all when a sentence goes to the AI. With the first word of a new answer the rest is dropped. If
    /// there is none, the voice goes on.
    may_replace: bool,
    /// The spoken sentence that the AI has now, until it is clear whether it was for Eyeline.
    judged: Option<String>,

    // While the person talks to somebody else.
    /// The sentence that is taken now was said to its name.
    is_called: bool,
    /// The AI answers such a sentence now, so that is spoken.
    was_called: bool,
    /// Until then an answer needs no name.
    asks_until: Option<Instant>,
    /// What was only shown of the last answer. They hear it when they come back.
    missed: Vec<String>,
    /// Another program has the microphone too.
    others_listen: bool,

    // Whether the AI is asked at all, while it saves the plan.
    /// The sentence that is taken now was spoken, and not typed.
    is_spoken: bool,
    /// Rises with each spoken sentence that the AI has nothing to say to, and falls with each that it answers.
    strays: u32,
    /// When somebody last spoke who did not mean Eyeline, as it seems.
    last_stray: Option<Instant>,
    /// When something was last done for the person, or somebody said its name.
    last_order: Option<Instant>,
    /// The AI has heard that the last sentence was perhaps not for it.
    is_doubted: bool,
    /// The words of the last sentence that nothing came of. Whoever says them once more means it.
    unheeded: Option<Vec<String>>,
    /// The words of the last sentence that the AI got, when it was spoken.
    last_told: Option<Vec<String>>,
    /// When the eye has last shown that it was not sure.
    unsure: Option<Instant>,

    question_appeared: Option<Instant>,

    usage: Usage,
    /// Sentences that the AI has got, until something comes of them. Only then they count as orders.
    orders: u32,
    /// The small model does the talk now.
    saves: bool,
    /// To be said once, in a quiet moment.
    news: VecDeque<String>,
}

/// What they have ordered last.
struct AtWork {
    text: String,
    /// Together with what it was at already, unless this has taken its place.
    all: String,
    since: Instant,
    /// When they have heard last that it is at it. Before that, the same.
    heard: Instant,
    /// It sounds as if it was for Eyeline.
    is_meant: bool,
    /// Something of it was seen or heard.
    shows: bool,
    /// Nothing came of it for so long that it has let the AI go on by itself.
    has_hung: bool,
}

impl AtWork {
    fn new(text: &str, now: Instant) -> AtWork {
        AtWork {
            text: text.into(),
            all: text.into(),
            since: now,
            heard: now,
            is_meant: aside::orders(text),
            shows: false,
            has_hung: false,
        }
    }
}

/// "Hello?"
struct Call {
    said: Vec<String>,
    at: Instant,
    is_answered: bool,
}

/// These are all their words so far.
struct Quiet {
    text: String,
    since: Instant,
    /// The AI is to begin with them as soon as nothing is in the way any more.
    waits: bool,
    /// It has heard that it may do what does no harm.
    is_long: bool,
}

struct Spoken {
    text: String,
    sentence: Option<Sentence>,
    /// When it was over.
    at: Instant,
}

#[derive(Clone, Copy, PartialEq, PartialOrd)]
enum Stopped {
    Nothing,
    Talk,
    /// Also what goes on in the background.
    All,
}

struct Letter {
    round: u64,
    text: String,
    sentence: Option<Sentence>,
    /// It is counted in `waiting`, because the AI has to hear it in any case, and nothing has been done for it without the AI.
    is_counted: bool,
    /// The person may go on with it.
    is_early: bool,
    /// The AI was asked once to begin with it before it is certain.
    was_tried: bool,
    stage: Stage,
    sight: Option<Sight>,
    is_called: bool,
    is_spoken: bool,
    /// Perhaps it was not said to Eyeline, and the AI is to hear that.
    is_perhaps: bool,
    /// The AI is to leave what it is at.
    is_instead: bool,
    /// What that was.
    before: Option<AtWork>,
    /// The AI has begun with these first words of it already.
    begun: Option<String>,
}

/// Whether a spoken sentence is worth what it costs.
#[derive(Clone, Copy, PartialEq)]
enum Worth {
    All,
    /// Perhaps it was not for Eyeline. The AI is asked about that too.
    Some,
    None,
}

#[derive(Clone, Copy, PartialEq)]
enum Stage {
    New,
    /// The hands do what they can. The number is how often more can be looked up.
    Deciding(u32),
    /// It waits for the end of the old answer, until then at the most. What still comes of that must not be taken for the new
    /// one.
    Following(Instant),
    /// It waits until the hands may move again after a "stop".
    Lifting,
    /// It waits for its picture, and for the list of what can be used in the app in front.
    Looking,
}

impl Conversation {
    pub fn new(parts: Parts, name: &str) -> Conversation {
        Conversation::on(System::here(), parts, name)
    }

    /// As it would be on this system.
    pub fn on(system: System, parts: Parts, name: &str) -> Conversation {
        let habits = parts.habits.map(Habits::read).unwrap_or_default();
        let reactions = parts.hands.map(|hands| Reactions::new(hands, system, habits));
        let state = BarState {
            mind: name.into(),
            knows_owner: parts.ears.knows_owner(),
            has_learnt: reactions.as_ref().is_some_and(Reactions::has_learnt),
            ..BarState::default()
        };
        Conversation {
            shown: state.clone(),
            state,
            changes: 0,
            is_over: false,
            now: Instant::now(),
            ears: parts.ears,
            voice: parts.voice,
            mind: parts.mind,
            screen: parts.screen,
            reactions,
            awake: false,
            knows_account: false,
            account_until: None,
            is_down: false,
            answering: false,
            was_asked: false,
            new_answer: true,
            sentences: Sentences::default(),
            held: String::new(),
            questions: Vec::new(),
            doing: String::new(),
            step_since: Instant::now(),
            thinks: String::new(),
            thinks_since: None,
            signs: (Instant::now(), 0),
            signed: None,
            lived: Instant::now(),
            is_past: false,
            has_worked: false,
            is_settled: false,
            left_looking: None,
            ending: None,
            holds_asked: 0,
            letters: VecDeque::new(),
            waiting: 0,
            round: 0,
            unanswered: None,
            at_work: None,
            draft: None,
            drafts: 0,
            blind: None,
            wants_ears: true,
            hears_anybody: false,
            told: None,
            hearing: false,
            began: None,
            began_in_voice: None,
            cut_voice: false,
            quiet: None,
            begun: None,
            call: None,
            last_spoken: None,
            has_acted: false,
            unfinished: None,
            joins: 0,
            may_join: false,
            hands_wait: false,
            spoke_at: None,
            stopped: Stopped::Nothing,
            talking: false,
            stopped_talking: None,
            voiced: Vec::new(),
            late: Vec::new(),
            is_late_old: false,
            hushed: false,
            paused: None,
            heedless: None,
            may_replace: false,
            judged: None,
            is_called: false,
            was_called: false,
            asks_until: None,
            missed: Vec::new(),
            others_listen: false,
            is_spoken: false,
            strays: 0,
            last_stray: None,
            last_order: None,
            is_doubted: false,
            unheeded: None,
            last_told: None,
            unsure: None,
            question_appeared: None,
            usage: parts.usage.map(Usage::read).unwrap_or_default(),
            orders: 0,
            saves: false,
            news: VecDeque::new(),
        }
    }

    pub fn state(&self) -> &BarState {
        &self.state
    }

    /// Goes up with every change of the state but one of the level, which comes 20 times a second. Whoever draws compares
    /// this number with the last one it saw.
    pub fn changes(&self) -> u64 {
        self.changes
    }

    /// The person has quit. Nothing happens here any more.
    pub fn is_over(&self) -> bool {
        self.is_over
    }

    /// When `handle` has to be called again even if there is no news, with `News::Clock`.
    pub fn next_wake(&self) -> Option<Instant> {
        if self.is_over {
            return None;
        }
        let began = self.began.map(|began| began + HEARING_TAKES);
        let question = self.question_appeared.map(|appeared| appeared + QUESTION_IS_NEW_FOR);
        let paused = self.paused.map(|paused| paused + LONGEST_PAUSE);
        let old_answer = self.letters.front().and_then(|letter| match letter.stage {
            Stage::Following(until) => Some(until),
            _ => None,
        });
        let hands = self.reactions.as_ref().and_then(Reactions::next_wake);
        let unsure = self.unsure.filter(|_| self.state.is_unsure).map(|unsure| unsure + UNSURE_FOR);
        let call = self.call.as_ref().filter(|call| !call.is_answered).map(|call| call.at + ANSWERS_CALL_AFTER);
        let harmless = self.lets_harmless_at();
        let quiet = self.spoke_at.filter(|_| self.may_let_hands_go_on()).map(|at| at + SPEAKS);
        let counts =
            self.thinks_since.map(|since| since + Duration::from_secs(COUNTS_AFTER.max(self.state.thinks_for + 1)));
        let all = [
            began,
            question,
            paused,
            old_answer,
            hands,
            unsure,
            call,
            quiet,
            harmless,
            counts,
            self.account_until,
            self.tells_at(),
        ];
        all.into_iter().flatten().min()
    }

    pub fn handle(&mut self, news: News, now: Instant) {
        if self.is_over {
            return;
        }
        self.now = now;
        self.tick();
        self.take_in(news);
        self.go_on();
        self.settle();
    }

    fn take_in(&mut self, news: News) {
        let now = self.now;
        match news {
            News::Begin => self.begin(),
            News::Heard(heard) => self.hear(heard),
            News::Silence => self.spoke(),
            News::Thought(thought) => self.think(thought),
            News::Seen(sight) => self.see(sight),
            News::Things { id, things } => self.with_hands(|hands| hands.saw(id, things, now)),
            News::Folders(folders) => self.with_hands(|hands| hands.found_folders(folders, now)),
            News::Acted { id, outcome } => self.with_hands(|hands| hands.acted(id, outcome, now)),
            News::Known { id, known } => self.with_hands(|hands| hands.knows(id, known, now)),
            News::Handled { id, done } => self.with_hands(|hands| hands.handled(id, &done, now)),
            News::Lifted { id, done } => self.with_hands(|hands| hands.lifted(id, done)),
            News::Clock => {}
            News::ToggleMicrophone => self.toggle_microphone(),
            News::Send(text) => self.send(text.trim()),
            News::Answer { id, allow } => {
                if !self.state.question_is_new {
                    self.decide(&id, allow);
                }
            }
            News::WorksAlone(on) => self.set_works_alone(on),
            News::Saving(saving) => {
                self.state.saving = saving;
                self.save_usage();
            }
            News::Aside(on) => self.set_aside(on),
            News::OthersListen(on) => self.set_others_listen(on),
            News::HearsAnybody(on) => {
                self.hears_anybody = on;
                self.ears.set_hears_anybody(on);
            }
            News::LooksAt(thing) => self.with_hands(|hands| hands.looks_at(thing)),
            News::Press(thing) => self.with_hands(|hands| hands.press(&thing)),
            News::Stop => self.stop(false),
            News::StopTask(id) => self.stop_task(id),
            News::ForgetHabits => {
                self.with_hands(Reactions::forget_habits);
                self.say_myself("I have forgotten what I had learnt.".into());
            }
            News::Retry => self.retry(),
            News::SignIn => self.sign_in(),
            News::CancelSignIn => self.cancel_sign_in(),
            News::Quit => self.quit(),
        }
    }

    fn with_hands(&mut self, act: impl FnOnce(&mut Reactions)) {
        if let Some(reactions) = &mut self.reactions {
            act(reactions);
        }
    }

    fn tick(&mut self) {
        let now = self.now;
        self.with_hands(|hands| hands.tick(now));
        if self.question_appeared.is_some_and(|appeared| now >= appeared + QUESTION_IS_NEW_FOR) {
            self.question_appeared = None;
            self.state.question_is_new = false;
        }
        self.account_until.take_if(|until| now >= *until);
        self.state.is_unsure &= self.unsure.is_some_and(|unsure| now < unsure + UNSURE_FOR);
        if self.began.is_some_and(|began| now >= began + HEARING_TAKES) {
            self.began = None;
            self.approve();
        }
        if let Some(call) = self.call.take_if(|call| !call.is_answered && now >= call.at + ANSWERS_CALL_AFTER)
            && self.only_calls(&call.said.join(" "))
        {
            self.call = Some(Call { is_answered: true, ..call });
            self.answer_call();
        }
        if self.paused.is_some_and(|paused| now >= paused + LONGEST_PAUSE) {
            if self.hearing {
                // It has no end, and would pause the voice again with its next word.
                self.heedless = Some(now);
            } else if self.may_replace && self.at_work.as_ref().is_some_and(|order| order.is_meant) {
                // They have ordered something else meanwhile, and the AI only takes its time.
                self.drop_old_words();
            }
            self.resume();
        }
        if self.tells_at().is_some_and(|at| now >= at) {
            let is_first = self.shows_nothing();
            if is_first {
                self.shows_work();
            } else if let Some(since) = self.at_step_since() {
                self.signs = (since, self.signs_of(since) + 1);
            }
            self.signed = Some(now);
            self.give(vec![if is_first { "This takes me a moment." } else { STILL }.into()]);
        }
        if self.hangs() {
            self.go_on_by_itself();
        }
    }

    /// "Thinking" stands there, and nothing has come from the AI for much longer than it ever thinks. The clock looks once a second then.
    fn hangs(&self) -> bool {
        let is_spoken_to = self.hearing || self.began.is_some() || self.draft.is_some() || self.is_undecided();
        let can_go_on = self.awake && self.state.problem.is_none() && self.questions.is_empty() && !self.state.is_aside;
        let order = self.at_work.as_ref().filter(|order| !order.has_hung && can_go_on && !is_spoken_to);
        self.thinks_since.is_some()
            && order.is_some_and(|order| self.now.duration_since(self.lived.max(order.since)) >= HANGS_AFTER)
    }

    /// The new message ends what it is at. A program that does not even hear that says so ten seconds later.
    fn go_on_by_itself(&mut self) {
        let unanswered = self.unanswered.clone();
        self.is_spoken = false;
        self.pass_on("Go on.", None, false);
        if let Some(order) = &mut self.at_work {
            (order.has_hung, order.shows) = (true, true);
        }
        // Whoever says "try again" after that means what they had ordered.
        self.unanswered = unanswered.or(self.unanswered.take());
        self.give(vec!["That took too long. I'm trying again.".into()]);
    }

    /// Everything that can go on without waiting goes on.
    fn go_on(&mut self) {
        let now = self.now;
        loop {
            self.with_hands(|hands| hands.go_on(now));
            match self.reactions.as_mut().and_then(Reactions::next_event) {
                Some(Event::Say(sentence)) => self.say_myself(sentence),
                Some(Event::NeedsAi(text)) => self.send_early(&text),
                Some(Event::IsKnown) => {
                    if let Some(draft) = self.draft.take() {
                        self.forget_draft(draft);
                    }
                    // The AI does not get it, so its questions about other things need not wait for that.
                    self.approve();
                }
                None if self.go_on_with_letter()
                    || self.let_hands_go_on()
                    || self.send_after_all()
                    || self.let_harmless_out()
                    || self.tell_news() => {}
                None => return,
            }
        }
    }

    /// In the first quiet moment, since nobody waits for it. True when it has been said.
    fn tell_news(&mut self) -> bool {
        let is_spoken_to = self.hearing || self.began.is_some() || self.draft.is_some() || self.state.is_aside;
        let is_quiet = !self.is_busy() && !self.talking && self.questions.is_empty() && self.state.problem.is_none();
        // Else it would talk into their answer.
        if is_spoken_to || !is_quiet || self.is_asking() || !self.awake {
            return false;
        }
        let Some(news) = self.news.pop_front() else { return false };
        // Whoever has switched it off meanwhile knows already.
        if news != KNOWS_VOICE || !self.hears_anybody {
            self.say_myself(news);
        }
        true
    }

    fn begin(&mut self) {
        self.mind.order(Order::WorksAlone(self.state.works_alone));
        self.save_usage();
        self.mind.order(Order::Start);
        self.open_ears();
        // The engine has to be there before the first "scroll down".
        self.screen.warm();
    }

    /// Whether the small model does the talk now. The person may have chosen something else, a window of the plan may have
    /// become full, or be over.
    fn save_usage(&mut self) {
        let clock = Clock::here();
        let saves = self.usage.saves(&self.state.mind, self.state.saving, clock);
        if self.saves != saves {
            self.saves = saves;
            self.mind.order(Order::SavesUsage(saves));
        }
        self.state.usage = self.usage.lines(&self.state.mind, clock);
        self.state.week = self.usage.glance(&self.state.mind, clock);
    }

    fn count_orders(&mut self, orders: u32, alone: bool) {
        if orders > 0 {
            let clock = Clock::here();
            self.usage.count(orders, alone, clock);
            self.state.usage = self.usage.lines(&self.state.mind, clock);
        }
    }

    // What the person does.

    fn toggle_microphone(&mut self) {
        (self.wants_ears, self.told) = (!self.state.hears, None);
        if self.wants_ears {
            self.set_aside(false);
            if self.others_listen {
                self.step_aside_for_call();
            }
            // Whoever switches it on is about to say something to it.
            self.strays = 0;
            self.open_ears();
        } else {
            self.ears.close();
            self.deafen();
        }
    }

    fn send(&mut self, text: &str) {
        if !text.is_empty() {
            self.drop_draft();
            self.hush();
            let sentence = self.reactions.is_some().then(Sentence::default);
            self.take(text, sentence);
        }
    }

    fn take(&mut self, text: &str, sentence: Option<Sentence>) {
        self.state.heard = text.into();
        let now = self.now;
        self.with_hands(|hands| hands.said(text, sentence.as_ref(), now));
        let ended_scroll = sentence.as_ref().is_some_and(Sentence::ended_scroll);
        let is_at_it = !self.is_free() || self.reactions.as_ref().is_some_and(|hands| hands.is_at(sentence.as_ref()));
        if means_stop(text) {
            let all = means_stop_all(text);
            if all || self.is_on() || ended_scroll || self.state.tasks.is_empty() {
                return self.stop(all);
            }
            // Nothing else goes on, so this is for the tasks. Their hands must not wait until the AI has understood it.
            self.stop_tasks();
            // What it has done already is not to be doubted.
            self.is_spoken = false;
            return self.pass_on(&format!("{text}{STOPPED}"), None, false);
        }
        match (agreement(text), self.questions.first()) {
            // It was about to get its yes.
            (Some(false), _) if self.state.works_alone => {
                self.decide_all(false);
                self.pass_on(text, sentence, aside::replaces(text));
            }
            (Some(yes), Some(question)) if !self.state.works_alone => {
                let id = question.id.clone();
                if self.paused.is_some() {
                    self.hush();
                }
                self.hushed = false;
                // A yes needs a click, since anybody in the room can say one. A no does not.
                if yes { self.give(vec!["Please press Allow.".into()]) } else { self.decide(&id, false) }
            }
            _ if self.wants_it_after_all(text) => {
                self.is_spoken = false;
                // While they sign in, it waits for that.
                if self.state.sign_in != SignIn::Waiting {
                    self.retry();
                }
            }
            _ if self.has_come(text) => {}
            // "Hello?", or the same order once more, while it is at it. The AI would begin anew because of that.
            _ if is_at_it && let Some(what) = self.nothing_new(text) => {
                // It can be the one that waits, for their yes.
                let is_free = self.questions.is_empty() || self.state.works_alone;
                let sign = if is_free { self.sign(what) } else { Some(NEEDS_OK.into()) };
                self.give(sign.into_iter().collect());
                if let Some(order) = &mut self.at_work {
                    order.heard = now;
                }
            }
            // So it would because of that, and nobody waits for an answer to it.
            _ if is_at_it && self.only_agrees(text) => {}
            _ if self.is_spoken && self.only_calls(text) => self.answer_call(),
            _ => self.pass_on(text, sentence, aside::replaces(text)),
        }
    }

    /// The AI has failed, and a new start may know nothing of what they had ordered.
    fn wants_it_after_all(&self, text: &str) -> bool {
        self.is_down && self.unanswered.as_ref().is_some_and(|(order, _)| wants_again(text, order))
    }

    /// "Hello?", "can you hear me?" while nothing goes on.
    fn only_calls(&self, text: &str) -> bool {
        let is_fresh =
            |since: Option<Instant>| since.is_some_and(|since| self.now.duration_since(since) < HEEDLESS_FOR);
        // The AI has just had nothing to say. Whoever says the same once more means it.
        let is_stray = is_fresh(self.last_stray) && self.unheeded.as_ref().is_some_and(|last| *last != words(text));
        // Then a film is on, or friends are there.
        let is_for_others = is_fresh(self.heedless) || is_stray || self.strays >= STRAYS_AT_FIRST;
        let is_silent = !self.talking || self.voiced.last().is_some_and(|last| last == HERE);
        // What came while they spoke is the better sign.
        let is_idle =
            self.is_free() && self.doing.is_empty() && self.questions.is_empty() && self.late.is_empty() && is_silent;
        let is_there = is_idle && !self.is_down && !self.state.is_aside;
        is_there && asks_whether_it_is_there(text) && (!is_for_others || calls_by_name(text))
    }

    /// Nobody has to ask the AI whether it is there.
    fn answer_call(&mut self) {
        // What it has asked them stays, for they may answer it next.
        if !self.answering && !self.is_asking() {
            self.state.reply = HERE.into();
        }
        self.give(vec![HERE.into()]);
    }

    /// "Okay", and they answer nothing with it.
    fn only_agrees(&self, text: &str) -> bool {
        aside::only_agrees(text) && !self.may_answer(text)
    }

    /// The AI has asked them something. Only what answers that, or another order, puts an end to it: they may think aloud first, or a film
    /// is on.
    fn may_answer(&self, text: &str) -> bool {
        let is_newer = !self.is_free() && self.new_answer;
        let is_over = is_newer && self.at_work.as_ref().is_some_and(|order| aside::answers(&order.text));
        // "Say yes and I send it." Nobody knows yet that nothing comes behind that.
        let may_wait = self.answering && !self.new_answer && self.is_past && aside::says_yes(text);
        !is_over && (self.has_asked() || may_wait)
    }

    /// "Come on", a question about the work, or the same order once more, while it is at it.
    fn nothing_new(&self, text: &str) -> Option<Driving> {
        let order = self.at_work.as_ref()?;
        if self.at_step_since().is_none() && self.now.duration_since(self.lived.max(order.since)) > SILENT_FOR {
            return None;
        }
        let is_late = self.now.duration_since(order.since) > REPEATS_AFTER;
        let what = nothing_new(text, &order.all, &self.doing, is_late)?;
        // "Go on" can be the answer to what it has asked them.
        let answers = what == Driving::On && !asks_whether_it_works(text) && self.may_answer(text);
        (!answers).then_some(what)
    }

    /// What they hear then, at once and without the AI. None: they have just heard it.
    fn sign(&mut self, what: Driving) -> Option<String> {
        // "Typing", as they read it. Where they read a title of the AI's own, "Fill in all rows", what it does stands behind it.
        let is_step = |step: &&str| *step != "Thinking" && step.split([' ', ',']).next().unwrap_or("").ends_with("ing");
        let behind = if self.is_past { "" } else { known(&self.doing) };
        let step = [self.state.doing.as_str(), behind].into_iter().find(is_step);
        let mut letters = step.unwrap_or("Working out the next step").chars();
        let step: String = letters.next().into_iter().flat_map(char::to_lowercase).chain(letters).collect();
        if what == Driving::On && self.signed.is_some_and(|at| self.now.duration_since(at) < SIGNS_APART) {
            return None;
        }
        self.signed = Some(self.now);
        Some(match what {
            Driving::On | Driving::Whether => STILL.into(),
            Driving::What => format!("I'm {step}."),
            Driving::HowLong => format!("I can't say how long. I'm {step}."),
        })
    }

    /// What they wait for has come while they said "come on". They hear it when they have finished, and the AI need not know.
    fn has_come(&self, text: &str) -> bool {
        !self.late.is_empty() && self.nothing_new(text).is_some()
    }

    /// When it says that this takes a moment, or that it is still at it. Nobody knows whether it has heard them when an AI thinks for long,
    /// and one step can take half a minute: a look at what happens, a wait for a button.
    fn tells_at(&self) -> Option<Instant> {
        let is_spoken_to = self.hearing || self.began.is_some();
        let is_quiet = !self.talking && !is_spoken_to && !self.state.is_aside && self.questions.is_empty();
        let order = self.at_work.as_ref().filter(|_| is_quiet && self.state.hears)?;
        if self.shows_nothing() {
            return Some(order.heard + TELLS_AFTER);
        }
        let since = self.at_step_since()?;
        let after = if self.signs_of(since) < MOST_SIGNS { STILL_AFTER } else { RARELY };
        Some(self.stopped_talking.map_or(since, |at| at.max(since)) + after)
    }

    /// The AI is at an order, and so far nobody has seen or heard anything of that.
    fn shows_nothing(&self) -> bool {
        !self.is_free() && self.at_work.as_ref().is_some_and(|order| order.is_meant && !order.shows)
    }

    /// Since when it does the same for them, the AI or the eye itself. None: it is at no step, or only thinks.
    fn at_step_since(&self) -> Option<Instant> {
        let is_step = !self.doing.is_empty() && !self.is_past && known(&self.doing) != THINKING;
        let is_the_ais = self.answering && self.was_asked && !self.is_settled && is_step;
        is_the_ais.then_some(self.step_since).or_else(|| self.reactions.as_ref()?.acts_since())
    }

    fn signs_of(&self, step: Instant) -> u32 {
        if self.signs.0 == step { self.signs.1 } else { 0 }
    }

    fn shows_work(&mut self) {
        if let Some(order) = &mut self.at_work {
            order.shows = true;
        }
    }

    // While they talk to somebody else.

    fn set_aside(&mut self, on: bool) {
        if self.state.is_aside == on {
            return;
        }
        (self.state.is_aside, self.state.is_in_call) = (on, false);
        (self.was_called, self.asks_until) = (false, None);
        self.missed.clear();
        if on {
            self.hush();
            self.heedless = None;
            // It came while they were saying so.
            self.missed.append(&mut self.late);
        }
    }

    /// They are in a call, or dictate to another program. What they say then is not for Eyeline, unless they call it by its name.
    /// Whoever has turned it back meanwhile is not turned away a second time.
    fn set_others_listen(&mut self, on: bool) {
        if std::mem::replace(&mut self.others_listen, on) == on {
            return;
        }
        if on && !self.state.is_aside {
            self.drop_draft();
            self.step_aside_for_call();
        } else if !on && self.state.is_in_call {
            let missed = std::mem::take(&mut self.missed);
            self.set_aside(false);
            if self.hearing && !self.talking {
                self.late.extend(missed);
            } else {
                self.give(missed);
            }
        }
    }

    fn step_aside_for_call(&mut self) {
        self.set_aside(true);
        self.state.is_in_call = true;
    }

    /// Everything is for it, or only what is said to its name while they talk to somebody else.
    fn is_for_it(&mut self, text: &str) -> bool {
        if !self.state.is_aside || calls_by_name(text) || aside::ends(text) {
            return true;
        }
        let is_answer = self.asks_until.is_some_and(|until| self.now < until);
        if is_answer {
            // Whoever has begun to answer can take their time.
            self.asks_until = Some(self.now + ANSWERS_WITHIN);
        }
        is_answer
    }

    /// Whether to listen, as the person says in this sentence. True when there was nothing else in it.
    fn turns(&mut self, text: &str) -> bool {
        if self.state.is_aside && aside::ends(text) {
            let missed = std::mem::take(&mut self.missed);
            if self.state.is_in_call && aside::is_only_its_name(text) {
                // The call goes on, so that is for the next sentence only.
                self.asks_until = Some(self.now + ANSWERS_WITHIN);
            } else {
                self.set_aside(false);
            }
            if aside::has_more(text) {
                self.late.extend(missed);
                return false;
            }
            self.state.heard = text.into();
            let here = HERE.to_string();
            if missed.is_empty() && !self.answering {
                self.state.reply.clone_from(&here);
            }
            // It is said when this sentence is over, which is now.
            self.late.push(here);
            self.late.extend(missed);
            if !self.questions.is_empty() && !self.state.works_alone {
                self.late.push(NEEDS_OK.into());
            }
            return true;
        }
        if self.state.is_aside || !aside::begins(text) {
            return false;
        }
        self.set_aside(true);
        self.state.heard = text.into();
        if aside::has_order(text) {
            let note = "\n(They talk to other people now. Do what this sentence orders. Go on with your work and do not wait \
                        for them.)";
            self.pass_on(&format!("{text}{note}"), None, false);
        }
        true
    }

    fn decide(&mut self, id: &str, allow: bool) {
        if self.questions.iter().any(|question| question.id == id) {
            self.mind.order(Order::Answer { id: id.into(), allow });
            self.forget(id);
        }
    }

    fn decide_all(&mut self, allow: bool) {
        for question in std::mem::take(&mut self.questions) {
            self.mind.order(Order::Answer { id: question.id, allow });
        }
    }

    fn forget(&mut self, id: &str) {
        self.questions.retain(|question| question.id != id);
    }

    fn set_works_alone(&mut self, on: bool) {
        self.state.works_alone = on;
        self.mind.order(Order::WorksAlone(on));
        self.approve();
    }

    /// Says yes to everything while it works alone. But not while the person speaks, since that can be a "stop", and not
    /// before the AI has heard what they said.
    fn approve(&mut self) {
        let is_on_its_way = self.waiting > 0 || self.draft.is_some() || self.is_undecided();
        let is_spoken_to = self.hearing || self.began.is_some() || is_on_its_way;
        if self.state.works_alone && !is_spoken_to {
            self.decide_all(true);
        }
    }

    /// Something goes on that a "stop" can be for, besides the tasks in the background.
    fn is_on(&self) -> bool {
        let hands_work = self.reactions.as_ref().is_some_and(|reactions| !reactions.doing().is_empty());
        !self.is_free() || self.talking || self.cut_voice || !self.doing.is_empty() || hands_work
    }

    fn stop_task(&mut self, id: String) {
        self.with_hands(|hands| hands.halt(Halt::Task(id.clone())));
        self.mind.order(Order::StopTask(id));
    }

    fn stop_tasks(&mut self) {
        let ids: Vec<String> = self.state.tasks.iter().map(|task| task.id.clone()).collect();
        ids.into_iter().for_each(|id| self.stop_task(id));
    }

    /// `all`: also what goes on in the background.
    fn stop(&mut self, all: bool) {
        // First what moves on the screen.
        self.with_hands(|hands| hands.stop(all));
        if let Some(call) = &mut self.call {
            // They want to hear nothing now.
            call.is_answered = true;
        }
        if all {
            self.stop_tasks();
        }
        (self.last_spoken, self.unfinished) = (None, None);
        self.hush();
        self.late.clear();
        self.drop_waiting();
        // Whoever stops an order has meant it, though nothing has come of it.
        (self.unanswered, self.judged, self.was_called, self.orders) = (None, None, false, 0);
        self.decide_all(false);
        if self.draft.take().is_some() {
            self.screen.forget();
        }
        // Also when nothing seems to go on: an answer may be about to begin.
        self.interrupt();
        self.mind.order(Order::Forget);
        self.say_rest();
        self.end();
    }

    /// What the AI could not answer is said to it again.
    fn retry(&mut self) {
        let told = self.state.problem.take();
        self.state.sign_in = SignIn::No;
        if self.is_down {
            match self.unanswered.clone() {
                Some((text, sentence)) => self.pass_on(&text, sentence, false),
                None => self.wake(),
            }
        }
        if self.wants_ears && !self.state.hears {
            self.told = told;
            self.open_ears();
        }
    }

    fn sign_in(&mut self) {
        if self.state.sign_in == SignIn::Needed {
            self.state.sign_in = SignIn::Waiting;
            self.state.problem = Some(APPROVE.into());
            self.mind.order(Order::SignIn);
        }
    }

    fn cancel_sign_in(&mut self) {
        if self.state.sign_in == SignIn::Waiting {
            self.state.sign_in = SignIn::Needed;
            self.state.problem = Some(self.signed_out());
            self.mind.order(Order::CancelSignIn);
        }
    }

    fn signed_in(&mut self, is_in: bool) {
        if self.state.sign_in != SignIn::Waiting {
            return;
        }
        if is_in {
            return self.retry();
        }
        self.state.sign_in = SignIn::Needed;
        self.state.problem = Some(format!("That did not work. You are still signed out of {}.", self.state.mind));
    }

    fn signed_out(&self) -> String {
        format!("You are signed out of {}.", self.state.mind)
    }

    fn quit(&mut self) {
        self.wants_ears = false;
        self.voice.hush();
        self.ears.close();
        self.is_over = true;
    }

    // What the microphone hears.

    /// When it cannot be opened, `Heard::Failed` says so later.
    fn open_ears(&mut self) {
        self.ears.open();
        self.state.hears = true;
    }

    /// No more comes from the microphone, not even the end of a sentence.
    fn deafen(&mut self) {
        self.state.hears = false;
        self.state.level = 0.0;
        self.heard_all();
    }

    fn hear(&mut self, heard: Heard) {
        if heard == Heard::KnowsOwner {
            // Also when the microphone has just been switched off.
            if !std::mem::replace(&mut self.state.knows_owner, true) {
                self.news.push_back(KNOWS_VOICE.into());
            }
            return;
        }
        if !self.state.hears {
            // It was on its way when the microphone was switched off.
            return;
        }
        if !matches!(heard, Heard::Failed(_)) {
            self.told = None;
        }
        match heard {
            Heard::Level(level) => self.state.level = level,
            Heard::Begins => {
                self.end_quiet();
                self.with_hands(Reactions::begin);
                self.call.take_if(|call| !call.is_answered);
                if !self.is_voice_near() && !self.hearing && !self.state.is_aside {
                    self.began = Some(self.now);
                }
            }
            Heard::Words(text) => self.hear_words(&text),
            Heard::Breath(text) => {
                if !self.is_own_voice(&text) && self.is_for_it(&text) {
                    self.react(&self.whole(&text), Moment::Breath);
                }
            }
            Heard::Pause(text) => {
                // Before the first words there is nothing to do, and nothing to send.
                if !text.trim().is_empty() && !self.is_own_voice(&text) && self.is_for_it(&text) {
                    self.part_from_first(&text);
                    let text = self.whole(&text);
                    self.react(&text, Moment::Pause);
                    self.end_quiet();
                    self.quiet = Some(Quiet { text: text.clone(), since: self.now, waits: false, is_long: false });
                    self.send_early(&text);
                    if self.only_calls(&text) {
                        self.call = Some(Call { said: words(&text), at: self.now, is_answered: false });
                    }
                }
            }
            Heard::Said(text) => self.hear_all(&text, false),
            Heard::Guess(text) => self.hear_all(&text, true),
            Heard::KnowsOwner => {}
            Heard::Failed(reason) => {
                self.deafen();
                // Whoever has no microphone could never get rid of it.
                if self.told.take().as_ref() != Some(&reason) {
                    self.state.problem = Some(reason);
                }
            }
        }
    }

    fn hear_words(&mut self, text: &str) {
        if self.is_own_voice(text) || self.begins_own_voice(text) || !self.is_for_it(text) {
            return;
        }
        let is_new = !std::mem::replace(&mut self.hearing, true);
        if is_new {
            self.screen.warm();
        }
        self.call.take_if(|call| !call.is_answered && call.said != words(text));
        if !self.stops(text) && (is_new || self.may_join) {
            let order = self.at_work.as_ref().map_or("", |order| order.all.as_str());
            // Their yes to what it has asked must not wait.
            let answers = agreement(text).is_some() && self.may_answer(text);
            let may_drive = may_ask_whether_it_works(text) || !answers && may_be_driving(text, order);
            self.let_them_finish(text, may_drive);
        }
        self.tell_that_they_speak();
        let whole = self.whole(text);
        self.state.heard.clone_from(&whole);
        if self.quiet.as_ref().is_some_and(|quiet| words(&quiet.text) != words(&whole)) {
            self.end_quiet();
        }
        if self.draft.as_ref().is_some_and(|draft| !draft.may_be_same(&whole)) {
            self.go_on_from_draft();
        }
        self.react(&whole, Moment::Speaking);
        if self.talking && self.paused.is_none() && self.interrupts(text) {
            self.pause();
            self.cut_voice = true;
        }
    }

    /// Two words may be a cough or a door. Three are somebody who speaks.
    fn interrupts(&self, text: &str) -> bool {
        let said = words(text);
        let is_heedless = self.heedless.is_some_and(|since| self.now.duration_since(since) < HEEDLESS_FOR);
        means_stop(text) || if is_heedless { said.iter().any(|word| word == "eyeline") } else { said.len() > 2 }
    }

    fn hear_all(&mut self, text: &str, is_guess: bool) {
        let is_for_it = !self.is_own_voice(text) && self.is_for_it(text);
        if is_for_it && self.may_join {
            // The same order so soon can be meant twice.
            let drives = self.at_work.as_ref().and_then(|order| nothing_new(text, &order.all, "", false)).is_some();
            self.let_them_finish(text, drives);
        }
        if is_for_it && !is_guess {
            self.part_from_first(text);
        }
        let mut sentence = self.reactions.as_mut().map(Reactions::end);
        if is_for_it {
            self.asks_until = None;
            let whole = self.whole(text);
            if self.unfinished.is_none() {
                self.joins = 0;
            }
            let first = self.unfinished.take().filter(|_| whole == text);
            let is_another = first.is_some();
            if let Some(first) = first.filter(|_| aside::begins(text)) {
                // They turn to somebody else, and it goes on with that.
                self.take_spoken(&first.text, first.sentence);
            }
            if is_another || is_guess {
                sentence = self.reactions.as_mut().zip(sentence).map(|(hands, sentence)| hands.take_back(&sentence));
            }
            if is_guess {
                // The hands do not get it.
                sentence = None;
            }
            let text = whole.as_str();
            let new =
                self.reactions.as_mut().zip(sentence.as_ref()).and_then(|(hands, old)| hands.hears_another(old, text));
            if new.is_some() {
                sentence = new;
                self.go_on_from_draft();
            }
            if self.state.is_aside || aside::begins(text) {
                self.drop_draft();
            }
            if self.stops(text) || self.begun.as_ref().is_some_and(|begun| words(begun) == words(text)) {
                self.state.heard = text.into();
            } else if !self.turns(text) {
                match self.draft.take() {
                    Some(draft) if !draft.is_over && draft.is_same(text) => self.finish(draft, sentence),
                    draft => {
                        self.draft = draft;
                        self.go_on_from_draft();
                        self.is_called = self.state.is_aside;
                        self.take_spoken(text, sentence);
                        self.is_called = false;
                    }
                }
            }
        }
        self.heard_all();
    }

    fn take_spoken(&mut self, text: &str, sentence: Option<Sentence>) {
        let is_free = self.is_free();
        self.is_spoken = true;
        self.take(text, sentence.clone());
        self.is_spoken = false;
        // Whoever goes on after a "stop" says something new. And work that was going on before must not end with the sentence.
        if is_free && !means_stop(text) {
            self.last_spoken = Some(Spoken { text: text.into(), sentence, at: self.now });
        }
    }

    // Letting them finish.

    /// Stops as soon as the word is there, and not only when they have finished. True when they say nothing else and that has
    /// been done.
    fn stops(&mut self, text: &str) -> bool {
        if !means_stop(text) {
            return false;
        }
        let all = means_stop_all(text);
        let wanted = if all { Stopped::All } else { Stopped::Talk };
        // Nobody sees that the AI still looks whether all is well, but it could begin something.
        let is_looking = self.is_settled && self.state.tasks.is_empty();
        if self.stopped < wanted && (all || is_looking || self.is_on()) {
            self.stop(all);
            self.stopped = wanted;
        }
        self.stopped != Stopped::Nothing
    }

    /// They speak again. If that is soon after a sentence and nothing has come of it, they had only paused: the AI forgets what
    /// it has begun and gets the whole. If it works already, its next step waits until they have finished. `asks`: they may only
    /// want to know whether it is at it. Then the AI goes on thinking until they say something else, and so it does for an "okay".
    fn let_them_finish(&mut self, text: &str, asks: bool) {
        if !self.is_busy() {
            return;
        }
        let now = self.now;
        // "Write to Kim." "Hello." "Press." "Okay."
        let belongs = |spoken: &Spoken| can_end(&spoken.text, text) || !asks && takes_name(&spoken.text);
        let nudges = (asks || self.only_agrees(text)) && !self.last_spoken.as_ref().is_some_and(belongs);
        let has_ended = self.draft.as_ref().is_none_or(|draft| draft.is_over);
        let is_fresh = !self.is_free() && !self.has_acted && has_ended && self.joins < MOST_JOINS;
        let was_soon = self.may_join;
        let is_soon = |spoken: &Spoken| is_fresh && (was_soon || now.duration_since(spoken.at) < GOES_ON_WITHIN);
        self.may_join = nudges && self.last_spoken.as_ref().is_some_and(is_soon);
        let Some(spoken) = self.last_spoken.take_if(|spoken| !nudges && is_soon(spoken)) else {
            if !std::mem::replace(&mut self.hands_wait, true) {
                self.mind.order(Order::Wait);
            }
            return;
        };
        if let Some(sentence) = spoken.sentence.clone() {
            self.with_hands(|hands| hands.go_on_with(sentence));
        }
        self.unfinished = Some(spoken);
        self.orders = self.orders.saturating_sub(1);
        self.usage.sent_again(Clock::here());
        self.joins += 1;
        self.with_hands(Reactions::learns_nothing);
        (self.judged, self.draft) = (None, None);
        self.drop_waiting();
        self.interrupt();
        self.screen.forget();
        self.end();
    }

    /// What only watches the screen for the AI ends with their first word, and nothing like it begins while they go on.
    fn tell_that_they_speak(&mut self) {
        let is_known = self.spoke_at.is_some_and(|at| self.now.duration_since(at) < SPEAKS_AGAIN);
        if self.answering && !is_known {
            self.spoke_at = Some(self.now);
            self.with_hands(Reactions::they_speak);
        }
    }

    /// "Scroll down" is an order of its own, also soon after another sentence, and it must not wait for the AI. The AI gets the
    /// first one again.
    fn part_from_first(&mut self, text: &str) {
        let is_whole = |first: &mut Spoken| Ending::of(&first.text) != Ending::Hanging;
        let is_simple = self.reactions.as_ref().is_some_and(|hands| hands.is_simple(text));
        let Some(first) = self.unfinished.take_if(|first| is_simple && is_whole(first)) else { return };
        self.with_hands(|hands| hands.go_on_with(Sentence::default()));
        self.take_spoken(&first.text, first.sentence);
        self.state.heard = text.into();
    }

    /// Together with what they had said before the pause.
    fn whole(&self, text: &str) -> String {
        // "No, don't" takes the order back.
        let is_another = means_stop(text) || agreement(text) == Some(false) || aside::begins(text);
        let Some(first) = self.unfinished.as_ref().filter(|_| !is_another) else { return text.into() };
        let first = first.text.trim_end_matches(|c: char| ".!?…".contains(c) || c.is_whitespace());
        let comma = if first.ends_with(',') { "" } else { "," };
        let is_i = words(text).first().is_some_and(|word| word == "i" || word.starts_with("i'"));
        let mut letters = text.chars();
        let begins = letters.next().map(|letter| if is_i { letter.into() } else { letter.to_lowercase().to_string() });
        format!("{first}{comma} {}{}", begins.unwrap_or_default(), letters.as_str())
    }

    /// They have finished, and the AI has heard them.
    fn may_let_hands_go_on(&self) -> bool {
        self.hands_wait && !self.hearing && self.letters.is_empty()
    }

    /// True when its hands go on now. As long as the engine takes them to speak, a watch that began would end at once.
    fn let_hands_go_on(&mut self) -> bool {
        let is_quiet = self.spoke_at.is_none_or(|at| self.now >= at + SPEAKS);
        let goes_on = is_quiet && self.may_let_hands_go_on();
        if goes_on {
            self.hands_wait = false;
            self.mind.order(Order::Release);
        }
        goes_on
    }

    /// A yes, a no and a stop are not for the hands.
    fn react(&mut self, text: &str, moment: Moment) {
        if self.questions.is_empty() && !means_stop(text) && !aside::begins(text) {
            let now = self.now;
            self.with_hands(|hands| hands.hear(text, moment, now));
        }
    }

    /// Nothing more comes of the sentence that was being heard.
    fn heard_all(&mut self) {
        self.stopped = Stopped::Nothing;
        (self.quiet, self.begun) = (None, None);
        self.drop_draft();
        if let Some(first) = self.unfinished.take() {
            // It was only a cough.
            self.take_spoken(&first.text, first.sentence);
        }
        self.drafts = 0;
        self.with_hands(|hands| drop(hands.end()));
        self.hearing = false;
        self.began = None;
        self.began_in_voice = None;
        self.cut_voice = false;
        (self.call, self.may_join) = (None, false);
        if !self.may_replace {
            self.resume();
        }
        self.say_late(self.waiting > 0 || self.is_undecided());
        self.approve();
    }

    /// Says what came while they spoke. `is_new`: the AI has got something new meanwhile, and the old answer is said only if that
    /// was not for Eyeline.
    fn say_late(&mut self, is_new: bool) {
        let late = std::mem::take(&mut self.late);
        let is_old = std::mem::take(&mut self.is_late_old) && !late.is_empty() && self.questions.is_empty();
        self.give(late);
        // "Okay" orders nothing.
        let is_okay = |order: &AtWork| agreement(&order.text) == Some(true) || aside::is_thanks(&order.text);
        if is_old && is_new && !self.at_work.as_ref().is_some_and(is_okay) {
            self.may_replace = true;
            self.pause();
        }
    }

    fn is_own_voice(&mut self, text: &str) -> bool {
        let in_voice = self.began_in_voice.unwrap_or_else(|| self.is_voice_near());
        self.began_in_voice = Some(in_voice);
        in_voice && is_echo(text, &self.voiced) || self.is_answered(text)
    }

    /// The words come one by one, and the first one alone could be an answer to it: "Now or later?" "Now." The end of the sentence tells.
    fn begins_own_voice(&self, text: &str) -> bool {
        let is_its = |sentence: &String| words(sentence).starts_with(&words(text));
        self.began_in_voice == Some(true) && !means_stop(text) && self.voiced.iter().any(is_its)
    }

    /// Their "Hello?" has got its answer before the ear has called it over. At the end it may read "Hi" there, and the microphone
    /// may have heard the answer too.
    fn is_answered(&self, text: &str) -> bool {
        let said = words(text);
        let is_call = |to: usize| asks_whether_it_is_there(&said[..to].join(" "));
        let is_mine = |from: usize| from == said.len() || is_echo(&said[from..].join(" "), &self.voiced);
        self.call.as_ref().is_some_and(|call| call.is_answered) && (1..=said.len()).any(|at| is_call(at) && is_mine(at))
    }

    fn is_voice_near(&self) -> bool {
        self.talking || self.stopped_talking.is_some_and(|at| self.now.duration_since(at) < HEARING_TAKES)
    }

    // What goes to the AI.

    fn is_busy(&self) -> bool {
        self.answering || self.waiting > 0 || self.is_undecided()
    }

    /// Nobody waits for it, though it may still look in silence whether all is well.
    fn is_free(&self) -> bool {
        let is_answering = self.answering && !self.is_settled;
        !is_answering && self.waiting == 0 && !self.is_undecided()
    }

    /// The engine has not said yet whether it knows a sentence that is over.
    fn is_undecided(&self) -> bool {
        let is_asked = |letter: &Letter| letter.sentence.as_ref().is_some_and(Sentence::is_asked);
        self.letters.iter().any(|letter| letter.round == self.round && !letter.is_early && is_asked(letter))
    }

    fn wake(&mut self) {
        self.is_down = false;
        (self.state.problem, self.state.sign_in) = (None, SignIn::No);
        self.mind.order(Order::Start);
    }

    /// `is_instead`: it takes the place of what the AI is at.
    fn pass_on(&mut self, text: &str, sentence: Option<Sentence>, is_instead: bool) {
        self.unanswered = Some((text.into(), sentence.clone()));
        (self.last_spoken, self.has_acted) = (None, false);
        let now = self.now;
        // "No, the blue one." In a film it is no order, but then nothing goes on that it could be about.
        let is_correction = is_instead && !self.is_free();
        let mut order = AtWork::new(text, now);
        order.is_meant |= is_correction;
        if let Some(before) = self.at_work.as_ref().filter(|_| !is_instead && !self.is_free()) {
            order.all = format!("{} {text}", before.all);
        }
        let before = self.at_work.replace(order);
        if let (Some(reactions), Some(sentence)) = (&mut self.reactions, &sentence) {
            reactions.finish(sentence, text, now);
        }
        let is_for_ai = sentence.as_ref().is_none_or(|sentence| sentence.is_for_ai() && !sentence.is_asked());
        let is_for_hands = sentence.as_ref().is_some_and(Sentence::is_for_hands);
        if self.talking && !is_for_hands {
            // Perhaps it was not for Eyeline.
            self.may_replace = true;
        } else if is_for_ai {
            // What the hands do alone leaves the answer that is still to come its voice.
            self.hush();
        }
        if is_for_ai {
            self.waiting += 1;
        }
        self.write(text, sentence, is_for_ai, false);
        if let Some(letter) = self.letters.back_mut() {
            (letter.is_instead, letter.before) = (is_instead, before);
        }
    }

    fn write(&mut self, text: &str, sentence: Option<Sentence>, is_counted: bool, is_early: bool) {
        let (round, text, stage, is_called) = (self.round, text.into(), Stage::New, self.is_called);
        let (was_tried, is_spoken, is_perhaps, is_instead, sight) = (is_early, self.is_spoken, false, false, None);
        let letter = Letter {
            round,
            text,
            sentence,
            is_counted,
            is_early,
            was_tried,
            stage,
            sight,
            is_called,
            is_spoken,
            is_perhaps,
            is_instead,
            before: None,
            begun: if is_early { None } else { self.begun.take() },
        };
        self.letters.push_back(letter);
    }

    /// Takes the next letter one stage further. False when it has to wait for something.
    fn go_on_with_letter(&mut self) -> bool {
        let Some(letter) = self.letters.front_mut() else { return false };
        let is_settled = self.reactions.as_ref().is_none_or(Reactions::is_settled);
        let is_wanted = letter.round == self.round;
        match letter.stage {
            Stage::New | Stage::Following(_) | Stage::Lifting if !is_wanted => drop(self.letters.pop_front()),
            // While the person can still go on, it leaves only when the hands of the AI wait.
            Stage::New if letter.is_early => {
                if !is_settled || self.draft.as_ref().is_some_and(|draft| !draft.holds) {
                    return false;
                }
                letter.stage = Stage::Lifting;
            }
            Stage::New if self.reactions.is_some() && letter.sentence.is_some() => {
                letter.stage = Stage::Deciding(MOST_LOOKS);
            }
            Stage::New => self.leave_to_ai(),
            Stage::Deciding(_) if !is_settled => return false,
            Stage::Deciding(_) if is_wanted && letter.sentence.as_ref().is_some_and(Sentence::is_asked) => {
                return self.ask_ai_meanwhile();
            }
            Stage::Deciding(looks) => {
                let (Some(reactions), Some(sentence)) = (&mut self.reactions, &letter.sentence) else { return false };
                if is_wanted && looks > 0 && sentence.is_open() {
                    letter.stage = Stage::Deciding(looks - 1);
                    reactions.advance(sentence, self.now);
                    return true;
                }
                let needs_ai = reactions.needs_ai(sentence);
                let begun = self.draft.take_if(|draft| draft.is_over && is_wanted);
                if !is_wanted {
                    self.letters.pop_front();
                } else if let Some(draft) = begun {
                    // The AI has begun with it already.
                    if !needs_ai {
                        self.forget_draft(draft);
                        return true;
                    }
                    self.letters.pop_front();
                    self.release(draft);
                    self.approve();
                } else if needs_ai {
                    if !letter.is_counted {
                        letter.is_counted = sentence.is_untouched();
                        self.waiting += 1;
                        if !self.talking {
                            self.hush();
                        }
                    }
                    self.leave_to_ai();
                } else if let Some(letter) = self.letters.pop_front() {
                    // The AI is still at that one.
                    if !self.is_free() && self.at_work.as_ref().is_some_and(|order| order.text == letter.text) {
                        self.at_work = letter.before.map(|order| AtWork { heard: self.now, ..order });
                    }
                    self.count_orders(1, true);
                    let last = self.unanswered.as_ref().and_then(|(_, sentence)| sentence.as_ref());
                    if letter.sentence.as_ref().zip(last).is_some_and(|(done, last)| done.is(last)) {
                        self.unanswered = None;
                    }
                    self.ears.learn(&letter.text, true);
                    self.last_order = Some(self.now);
                    self.may_replace = false;
                    self.resume();
                    self.approve();
                }
            }
            // Work that goes on is not waited for. Of a silent look nothing comes any more.
            Stage::Following(_) if self.is_settled => letter.stage = Stage::Lifting,
            // Nor for one of which not a word has come: then the voice only says that it is at it.
            Stage::Following(until)
                if self.answering && !self.new_answer && self.doing.is_empty() && self.now < until =>
            {
                return false;
            }
            Stage::Following(_) => letter.stage = Stage::Lifting,
            Stage::Lifting if self.reactions.as_mut().is_some_and(|hands| !hands.lift()) => return false,
            Stage::Lifting => self.look_for_letter(),
            Stage::Looking => {
                let is_listing = is_wanted && self.reactions.as_ref().is_some_and(Reactions::is_listing);
                // Once the AI is there it has said what the person pays for, and the right model gets the first sentence.
                let is_waking = is_wanted && (!self.awake || self.account_until.is_some());
                if letter.sight.is_none() || is_listing || is_waking {
                    return false;
                }
                // The last thing before it hears them: as soon as its long wait is over, it would go on with the old work.
                let ends_work = std::mem::take(&mut letter.is_instead) && !letter.is_perhaps && self.answering;
                if let Some(hands) = self.reactions.as_mut().filter(|_| is_wanted) {
                    if ends_work {
                        hands.break_off();
                    }
                    // One that arrives later would end the new work.
                    if !hands.lift() {
                        return false;
                    }
                }
                let Some(sight) = letter.sight.take() else { return false };
                self.send_letter(sight);
            }
        }
        true
    }

    /// Only the AI can make something of the first letter. A spoken one has to be worth what it costs.
    fn leave_to_ai(&mut self) {
        let Some(letter) = self.letters.front() else { return };
        let (text, is_spoken) = (letter.text.clone(), letter.is_spoken);
        // What was said to its name while they talk to others, or what the hands have begun, is not to be doubted.
        let is_certain = letter.is_called || !letter.sentence.as_ref().is_none_or(Sentence::is_untouched);
        if is_spoken && !is_certain {
            let worth = self.worth(&text);
            if self.needs_no_answer(&text) {
                return self.withdraw();
            }
            if worth == Worth::None {
                (self.unheeded, self.last_stray) = (Some(words(&text)), Some(self.now));
                self.withdraw();
                return self.is_unsure();
            }
            if let Some(letter) = self.letters.front_mut() {
                letter.is_perhaps = worth == Worth::Some;
            }
        }
        self.is_doubted = self.letters.front().is_some_and(|letter| letter.is_perhaps);
        self.last_told = is_spoken.then(|| words(&text));
        self.follow_old_answer();
    }

    /// While it saves the plan, the AI is asked about each sentence all the same. But when it has had nothing to say more often than
    /// something, a film is on, or friends are there. Then it is only asked about what sounds like an order, and at last only when
    /// somebody says "Eyeline". The first order opens everything again.
    fn worth(&mut self, text: &str) -> Worth {
        // A window of the plan may have ended while nobody spoke.
        self.save_usage();
        if self.last_stray.is_some_and(|last| self.now.duration_since(last) > QUIET_AFTER) {
            self.strays = 0;
        }
        let is_said_again = self.unheeded.as_ref().is_some_and(|unheeded| *unheeded == words(text));
        if !self.saves || calls_by_name(text) || is_said_again {
            (self.strays, self.last_order) = (0, Some(self.now));
            return Worth::All;
        }
        if self.strays >= STRAYS_AT_MOST {
            return Worth::None;
        }
        // Whoever was asked something is likely to answer. But the AI may have asked a film.
        let is_asked = self.is_asking() && !self.is_doubted;
        if aside::orders(text) || is_asked || !self.questions.is_empty() {
            return Worth::All;
        }
        if self.strays >= STRAYS_AT_FIRST && self.doing.is_empty() {
            return Worth::None;
        }
        let is_near = self.last_order.is_some_and(|last| self.now.duration_since(last) < STAYS_NEAR);
        if is_near && self.strays == 0 { Worth::All } else { Worth::Some }
    }

    /// Its last answer has asked them something.
    fn is_asking(&self) -> bool {
        self.state.reply.trim_end().ends_with('?')
    }

    /// The same, though it may have said more behind it: "Shall I send it? It goes to three people."
    fn has_asked(&self) -> bool {
        self.state.reply.split_whitespace().any(|word| word.ends_with('?'))
    }

    /// "Thank you" costs as much as an order, and nobody waits for an answer.
    fn needs_no_answer(&self, text: &str) -> bool {
        let is_at_work = !self.doing.is_empty() || self.waiting > 1 || (self.answering && !self.is_settled);
        self.saves && aside::is_thanks(text) && !self.has_asked() && self.questions.is_empty() && !is_at_work
    }

    /// The first letter goes to nobody.
    fn withdraw(&mut self) {
        self.letters.pop_front();
        self.waiting = self.waiting.saturating_sub(1);
        if self.waiting == 0 {
            self.unanswered = None;
        }
        self.may_replace = false;
        self.with_hands(Reactions::learns_nothing);
        if !self.hearing {
            self.resume();
        }
        self.approve();
    }

    /// They may have meant it after all, and can say the name. Friends who go on talking do not see that all the time.
    fn is_unsure(&mut self) {
        if self.unsure.is_none_or(|unsure| self.now.duration_since(unsure) >= UNSURE_AGAIN_AFTER) {
            (self.unsure, self.state.is_unsure) = (Some(self.now), true);
        }
    }

    fn follow_old_answer(&mut self) {
        if self.is_down {
            if self.state.sign_in == SignIn::Waiting {
                // It would only fail again. `unanswered` keeps the text until they have signed in.
                return self.drop_waiting();
            }
            self.wake();
        }
        if let Some(letter) = self.letters.front_mut() {
            // The old answer may also be one that is only shown while they talk to somebody else.
            let waits = self.may_replace || letter.is_called;
            letter.stage = Stage::Following(if waits { self.now + OLD_ANSWER_TAKES } else { self.now });
        }
    }

    fn look_for_letter(&mut self) {
        let now = self.now;
        if let Some(letter) = self.letters.front_mut() {
            letter.stage = Stage::Looking;
            self.screen.look();
            if let Some(reactions) = &mut self.reactions {
                reactions.begin_list(&letter.text, now);
            }
        }
    }

    /// The first letter has its picture.
    fn see(&mut self, sight: Sight) {
        if let Some(letter) = self.letters.front_mut().filter(|letter| letter.stage == Stage::Looking) {
            letter.sight = Some(sight);
        }
    }

    /// The first letter has all that it waited for.
    fn send_letter(&mut self, sight: Sight) {
        let list = self.reactions.as_mut().map(Reactions::take_list).unwrap_or_default();
        let Some(letter) = self.letters.pop_front() else { return };
        if letter.round != self.round {
            // The AI does not get to see it.
            return self.screen.forget();
        }
        let note = match (&self.reactions, &letter.sentence) {
            (Some(reactions), Some(sentence)) => reactions.note(sentence) + &reactions.hint(sentence),
            _ => String::new(),
        };
        let begun = letter.begun.as_ref().map(|begun| {
            format!("\n(You had “{begun}” of this already and have begun with it. What you have done for that is done: go on from there.)")
        });
        let note = begun.unwrap_or_default() + &note;
        let (now, is_busy) = (self.now, self.answering && !self.is_settled);
        self.with_hands(|hands| hands.asks(&letter.text, letter.sentence.as_ref(), is_busy, now));
        if let Some(draft) = self.draft.as_mut().filter(|_| letter.is_early) {
            draft.is_told = true;
        } else {
            self.was_called = letter.is_called || (is_busy && self.was_called);
            self.waiting = self.waiting.saturating_sub(1);
            // One that the AI was to begin with early is counted since the sentence was over.
            self.orders += u32::from(!letter.is_early);
            self.save_usage();
            self.begin_answer();
            self.with_hands(Reactions::told);
        }
        // While the AI works on something, nobody can tell whether what it does next is for this sentence. And it says little
        // about one that only the hands had to do.
        let is_judged = self.doing.is_empty() && (letter.is_early || letter.is_counted);
        self.judged = is_judged.then(|| letter.text.clone());
        let perhaps = if letter.is_perhaps { PERHAPS } else { "" };
        let order = self.message(letter.text + &note + &list + perhaps, sight);
        self.mind.order(order);
        self.approve();
    }

    /// From here on it is a new answer, whatever came of the old one.
    fn begin_answer(&mut self) {
        self.left_looking = self.is_settled.then_some(self.now);
        (self.answering, self.was_asked) = (true, true);
        (self.new_answer, self.is_past) = (true, true);
        (self.has_worked, self.is_settled) = (false, false);
        self.hushed = false;
        self.held.clear();
        self.sentences.rest();
        // It has not thought about this one yet.
        self.thinks.clear();
        self.thinks_since = None;
    }

    fn message(&mut self, text: String, sight: Sight) -> Order {
        if self.state.problem == self.blind {
            self.state.problem = None;
        }
        self.blind = None;
        match sight {
            Sight::Picture(picture) => Order::Tell { text, picture: Some(picture) },
            Sight::Same => Order::Tell { text, picture: None },
            Sight::Failed(reason) => {
                self.state.problem = Some(reason.clone());
                self.blind = Some(reason);
                let text = text + "\n(There is no picture: the screen cannot be seen right now.)";
                Order::Tell { text, picture: None }
            }
        }
    }

    fn drop_waiting(&mut self) {
        self.round += 1;
        self.waiting = 0;
    }

    // What goes to the AI early.

    /// The person pauses and may have finished. The AI can begin, and nothing of that is shown, said or done before it is
    /// certain.
    fn send_early(&mut self, text: &str) {
        let sentence = self.reactions.as_ref().map(|reactions| reactions.sentence().clone());
        if !self.awake
            || self.is_down
            || self.draft.is_some()
            // It works on the beginning, and gets the rest of it when they have finished.
            || self.begun.is_some()
            || self.drafts >= MOST_DRAFTS
            || !self.questions.is_empty()
            // What comes from the background in the meantime would be lost with the draft.
            || !self.state.tasks.is_empty()
            || means_stop(text)
            || asks_whether_it_is_there(text)
            || self.has_come(text)
            // Nobody waits for an answer to that, and mostly the order comes behind it.
            || self.only_agrees(text)
            || self.state.is_aside
            || aside::begins(text)
            || Ending::of(text) == Ending::Hanging
            || sentence.as_ref().is_some_and(|sentence| !sentence.is_for_ai())
        {
            return;
        }
        // The voice is silent while they speak over it, and it goes on if that was not for Eyeline.
        if self.is_busy() || (self.talking && self.paused.is_none()) {
            if let Some(quiet) = &mut self.quiet {
                quiet.waits = true;
            }
            return;
        }
        self.hold();
        self.draft = Some(Draft::new(text));
        self.drafts += 1;
        self.write(text, sentence, false, true);
    }

    /// They still pause, and what was in the way has ended: an answer, or the voice. True when the AI begins now.
    fn send_after_all(&mut self) -> bool {
        let is_new = |quiet: &Quiet| self.now < quiet.since + QUIET_AT_MOST;
        let waits = |quiet: &mut Quiet| (std::mem::take(&mut quiet.waits) && is_new(quiet)).then(|| quiet.text.clone());
        let Some(text) = self.quiet.as_mut().and_then(waits) else { return false };
        self.send_early(&text);
        self.draft.is_some()
    }

    /// True when what the AI has ready may go out now, if it does no harm.
    fn let_harmless_out(&mut self) -> bool {
        if self.lets_harmless_at().is_none_or(|at| self.now < at) {
            return false;
        }
        self.mind.order(Order::Harmless(true));
        self.quiet.as_mut().is_some_and(|quiet| !std::mem::replace(&mut quiet.is_long, true))
    }

    /// When what the AI has ready for these words is done, if it does no harm. Not when the words themselves speak of something that does.
    fn lets_harmless_at(&self) -> Option<Instant> {
        let quiet = self.quiet.as_ref().filter(|quiet| !quiet.is_long && self.questions.is_empty())?;
        self.draft.as_ref().filter(|draft| draft.holds && !draft.is_over && draft.is_same(&quiet.text))?;
        self.reactions.as_ref().is_none_or(|hands| hands.sentence().is_for_ai()).then_some(())?;
        needs_no_care(&quiet.text).then_some(())?;
        match Ending::of(&quiet.text) {
            Ending::Whole => Some(quiet.since + LACKS_NOTHING),
            Ending::Open => Some(quiet.since + COULD_BE_ALL),
            Ending::Hanging => None,
        }
    }

    /// They speak again.
    fn end_quiet(&mut self) {
        if self.quiet.take().is_some_and(|quiet| quiet.is_long) && self.draft.is_some() {
            self.mind.order(Order::Harmless(false));
        }
    }

    /// The person goes on. When the AI has done something for the beginning, that stays, and it hears the whole like whatever is said while
    /// it works. Else it forgets what it has begun.
    fn go_on_from_draft(&mut self) {
        let Some(draft) = self.draft.take_if(|draft| draft.has_acted && !draft.is_over) else {
            return self.drop_draft();
        };
        let sentence = self.reactions.as_mut().map(|hands| {
            hands.leave_to_ai();
            hands.sentence().clone()
        });
        self.with_hands(Reactions::learns_nothing);
        self.with_hands(Reactions::told);
        self.unanswered = Some((draft.text.clone(), sentence));
        self.last_told = Some(words(&draft.text));
        self.at_work = Some(AtWork::new(&draft.text, self.now));
        self.orders += 1;
        self.begin_answer();
        // Nobody asks whether they had finished: something has come of it.
        (self.last_spoken, self.has_acted, self.hands_wait) = (None, true, true);
        self.mind.order(Order::Wait);
        self.begun = Some(draft.text);
        draft.thoughts.into_iter().for_each(|thought| self.follow(thought));
    }

    fn hold(&mut self) {
        self.mind.order(Order::Hold);
        self.holds_asked += 1;
    }

    /// The sentence of the first letter is over, and the engine takes its time to say whether it knows it. The AI can begin
    /// meanwhile, and nothing of that is shown, said or done before the engine has answered. True when it is asked now.
    fn ask_ai_meanwhile(&mut self) -> bool {
        let Some(letter) = self.letters.front_mut().filter(|letter| !letter.was_tried && !letter.is_called) else {
            return false;
        };
        let Some(sentence) = letter.sentence.clone().filter(Sentence::is_for_ai) else { return false };
        let is_working = self.answering || self.waiting > 0;
        let can_begin = self.awake && !self.is_down && !is_working && !self.talking && self.draft.is_none();
        if !can_begin || !self.state.tasks.is_empty() || !self.questions.is_empty() {
            return false;
        }
        letter.was_tried = true;
        let draft = Draft { is_over: true, ..Draft::new(&letter.text) };
        self.write(&draft.text, Some(sentence), false, true);
        // Before the one that waits for the engine.
        self.letters.rotate_right(1);
        self.draft = Some(draft);
        self.hold();
        true
    }

    /// The AI has said whether its hands can wait.
    fn know_of_hold(&mut self, holds: bool) {
        self.holds_asked = self.holds_asked.saturating_sub(1);
        // An answer to an earlier one says nothing about this draft.
        let Some(draft) = self.draft.as_mut().filter(|draft| self.holds_asked == 0 && !draft.holds) else { return };
        if holds {
            draft.holds = true;
            return;
        }
        // It hears the sentence when it is over, like any other.
        self.draft = None;
        self.drafts = self.drafts.saturating_sub(1);
        // An older one that waits for its picture stays until that has come.
        self.letters.retain(|letter| !letter.is_early || letter.round != self.round);
    }

    /// The person had finished. The answer that was begun counts, and what the AI has done with it so far happens now. Unless
    /// the engine may still know the order: then all of it waits for that.
    fn finish(&mut self, draft: Draft, sentence: Option<Sentence>) {
        if sentence.as_ref().is_some_and(Sentence::can_be_known) {
            let text = draft.text.clone();
            self.draft = Some(Draft { is_over: true, ..draft });
            return self.take_spoken(&text, sentence);
        }
        self.state.heard = draft.text.clone();
        let now = self.now;
        self.with_hands(|hands| hands.said(&draft.text, sentence.as_ref(), now));
        self.unanswered = Some((draft.text.clone(), sentence.clone()));
        self.last_spoken = Some(Spoken { text: draft.text.clone(), sentence, at: now });
        self.has_acted = draft.has_acted;
        self.release(draft);
    }

    /// The AI has begun with this sentence, and it is for the AI.
    fn release(&mut self, draft: Draft) {
        self.orders += 1;
        self.last_told = Some(words(&draft.text));
        self.at_work = Some(AtWork::new(&draft.text, self.now));
        if self.is_late_old {
            // Before anything of the new answer gets among it.
            self.say_late(true);
        }
        // It is silent because they speak, and the new answer takes its place.
        self.may_replace |= self.talking;
        if draft.is_told {
            self.with_hands(Reactions::told);
            self.begin_answer();
        } else {
            self.waiting += 1;
        }
        self.mind.order(Order::Release);
        if self.hands_wait {
            // They speak already again.
            self.mind.order(Order::Wait);
        }
        draft.thoughts.into_iter().for_each(|thought| self.follow(thought));
    }

    /// The person goes on, so the AI must forget what it has begun. A sentence that is over cannot go on.
    fn drop_draft(&mut self) {
        if let Some(draft) = self.draft.take_if(|draft| !draft.is_over) {
            self.with_hands(Reactions::learns_nothing);
            self.forget_draft(draft);
        }
    }

    /// Nothing comes of what the AI has begun with it.
    fn forget_draft(&mut self, draft: Draft) {
        // One that waits for its picture is still in the way until that has come.
        for letter in self.letters.iter_mut().filter(|letter| letter.is_early) {
            letter.round = NEVER;
        }
        if draft.is_told {
            self.judged = None;
            self.usage.sent_again(Clock::here());
            self.interrupt();
            self.screen.forget();
        } else {
            self.mind.order(Order::Release);
        }
    }

    // What the AI does.

    fn interrupt(&mut self) {
        self.mind.order(Order::Interrupt);
        self.hands_wait = false;
        if self.is_down {
            return;
        }
        let ending = self.ending.map_or(0, |(ending, _)| ending);
        self.ending = Some((ending + 1, self.now));
    }

    fn think(&mut self, thought: Thought) {
        self.lived = self.now;
        if let Some(thought) = self.not_of_old_answer(thought) {
            let thought = match &mut self.draft {
                Some(draft) => draft.keep(thought),
                None => Some(thought),
            };
            thought.into_iter().for_each(|thought| self.follow(thought));
        }
    }

    /// Nothing that an interrupted answer still says gets into the next one.
    fn not_of_old_answer(&mut self, thought: Thought) -> Option<Thought> {
        let Some((ending, since)) = self.ending else { return Some(thought) };
        if self.now.duration_since(since) > INTERRUPTING_TAKES {
            self.ending = None;
            return Some(thought);
        }
        match thought {
            Thought::Done => self.ending = (ending > 1).then_some((ending - 1, since)),
            Thought::Asks { id, .. } => self.mind.order(Order::Answer { id, allow: false }),
            Thought::Saying(_) | Thought::Doing(_) | Thought::Settled | Thought::AskedNoMore(_) | Thought::WentOut => {}
            Thought::Ready
            | Thought::Background(_)
            | Thought::Failed(_)
            | Thought::SignedOut
            | Thought::SignedIn(_)
            | Thought::Holds(_)
            | Thought::Account(_)
            | Thought::Plan(_)
            | Thought::Share(_) => return Some(thought),
        }
        None
    }

    fn follow(&mut self, thought: Thought) {
        let left = if thought.is_of_answer() { self.left_looking.take() } else { None };
        match thought {
            // The end of the answer before.
            Thought::Done if left.is_some_and(|left| self.now.duration_since(left) < LATE_END_TAKES) => {}
            Thought::Ready => {
                self.awake = true;
                let is_automatic = self.state.saving == Some(Saving::Automatic);
                let is_known = self.knows_account || self.usage.knows_account(&self.state.mind);
                self.account_until = (is_automatic && !is_known).then(|| self.now + ACCOUNT_TAKES);
            }
            Thought::Saying(piece) => {
                self.shows_work();
                self.say(&piece);
            }
            // That is the silent look itself.
            Thought::Doing(what) if self.is_settled && is_looking(known(&what)) => {}
            // What it is thinking about is no step. It does not even say that the sentence was meant for it.
            Thought::Doing(what) if known(&what) == THINKING && what != THINKING => self.thinks = shown(&what).into(),
            Thought::Doing(what) => {
                // Work that was going on already, or belongs to the old answer, says nothing about the new sentence.
                let is_old = !self.doing.is_empty() || (!self.new_answer && !self.letters.is_empty());
                if !is_old {
                    self.take_as_meant(true);
                }
                self.say_rest();
                (self.answering, self.has_acted) = (true, true);
                (self.has_worked, self.is_settled) = (true, false);
                if !is_looking(known(&what)) {
                    self.shows_work();
                }
                let now = self.now;
                self.with_hands(|hands| hands.mind_acts(known(&what), now));
                self.thinks.clear();
                (self.doing, self.is_past, self.step_since) = (what, false, now);
            }
            Thought::Asks { id, what } => {
                (self.has_acted, self.is_settled) = (true, false);
                self.take_as_meant(true);
                self.with_hands(Reactions::learns_nothing);
                self.questions.push(Question { id, text: what });
                if self.state.works_alone {
                    self.approve();
                } else if !self.is_silent() {
                    self.hushed = false;
                    self.speak(vec![NEEDS_OK.into()]);
                }
            }
            Thought::AskedNoMore(id) => self.forget(&id),
            Thought::Background(tasks) => self.state.tasks = tasks,
            Thought::Settled => self.settle_answer(),
            Thought::Done => {
                if self.held.trim() == ASIDE {
                    self.take_as_meant(false);
                    self.set_aside(true);
                }
                self.say_rest();
                if self.was_called && self.state.reply.trim_end().ends_with('?') {
                    self.asks_until = Some(self.now + ANSWERS_WITHIN);
                }
                self.was_called = false;
                // It may have worked on it for long.
                if self.has_worked {
                    self.last_order = Some(self.now);
                }
                let reply = if self.new_answer { String::new() } else { self.state.reply.clone() };
                let now = self.now;
                self.with_hands(|hands| hands.answered(&reply, now));
                self.end();
                if self.waiting == 0 && !self.is_undecided() {
                    self.unanswered = None;
                    self.take_as_not_meant();
                }
            }
            Thought::Failed(reason) => self.fall(reason),
            Thought::SignedOut => {
                self.fall(self.signed_out());
                self.state.sign_in = SignIn::Needed;
            }
            Thought::SignedIn(is_in) => self.signed_in(is_in),
            Thought::Holds(holds) => self.know_of_hold(holds),
            Thought::WentOut => {
                if let Some(draft) = &mut self.draft {
                    draft.has_acted = true;
                }
            }
            Thought::Account(account) => {
                (self.knows_account, self.account_until) = (true, None);
                self.news.extend(self.usage.learn_account(account, &self.state.mind, self.state.saving));
                self.save_usage();
            }
            Thought::Plan(plan) => {
                self.news.extend(self.usage.learn(plan, &self.state.mind, self.state.saving, Clock::here()));
                self.save_usage();
            }
            Thought::Share(share) => {
                self.news.extend(self.usage.learn_share(share, &self.state.mind, self.state.saving, Clock::here()));
                self.save_usage();
            }
        }
    }

    /// It cannot go on, and has to be started again.
    fn fall(&mut self, reason: String) {
        (self.judged, self.was_called, self.strays) = (None, false, 0);
        self.with_hands(Reactions::learns_nothing);
        self.hush();
        self.late.clear();
        self.drop_waiting();
        self.end();
        self.draft = None;
        (self.ending, self.holds_asked, self.hands_wait) = (None, 0, false);
        // Its program may go on running, and the first step of the next answer would wait for the sentence that was spoken just now.
        self.mind.order(Order::Release);
        self.awake = false;
        self.is_down = true;
        // A new start remembers no picture.
        self.screen.forget();
        self.questions.clear();
        self.state.tasks.clear();
        (self.state.problem, self.state.sign_in) = (Some(reason), SignIn::No);
    }

    /// The order is carried out, and the person has been told so. From here on the AI only looks whether all is well.
    fn settle_answer(&mut self) {
        self.say_rest();
        // It has done nothing for the newest sentence yet, so this is about an older one.
        if !self.has_worked {
            return;
        }
        if self.letters.is_empty() {
            self.take_as_meant(true);
        }
        self.doing.clear();
        // What they say now is something new.
        (self.is_settled, self.last_spoken) = (true, None);
        let reply = self.state.reply.clone();
        self.with_hands(|hands| hands.settles(Some(&reply)));
    }

    fn end(&mut self) {
        (self.answering, self.was_asked) = (false, false);
        self.is_settled = false;
        self.new_answer = true;
        self.hushed = false;
        self.doing.clear();
        self.thinks.clear();
    }

    fn say(&mut self, piece: &str) {
        (self.answering, self.is_past) = (true, true);
        self.held += piece;
        // Not shown or said until it is clear that this is an answer.
        let begun = self.held.trim();
        if NOTHING.starts_with(begun) || ASIDE.starts_with(begun) {
            return;
        }
        if std::mem::take(&mut self.is_settled) {
            // It has found something after all.
            self.with_hands(|hands| hands.settles(None));
        }
        if self.new_answer {
            self.take_as_meant(false);
            (self.new_answer, self.has_acted) = (false, true);
            self.state.reply.clear();
            if self.is_silent() {
                self.missed.clear();
            }
        }
        self.state.reply += &self.held;
        let sentences = self.sentences.add(&self.held);
        self.held.clear();
        self.speak(sentences);
    }

    /// The AI does something about the sentence, or only says something to it, so it was for Eyeline. What the voice had still to say
    /// is over.
    fn take_as_meant(&mut self, acts: bool) {
        let orders = std::mem::take(&mut self.orders);
        // Not when only something has ended that went on in the background.
        if orders > 0 {
            self.strays = if acts { 0 } else { self.strays.saturating_sub(1) };
            self.last_order = if acts { Some(self.now) } else { self.last_order };
        }
        self.unheeded = None;
        self.count_orders(orders, false);
        if let Some(judged) = self.judged.take() {
            self.ears.learn(&judged, true);
        }
        if self.may_replace {
            self.drop_old_words();
        }
    }

    /// There is something new to say, or to do.
    fn drop_old_words(&mut self) {
        (self.may_replace, self.heedless) = (false, None);
        if self.talking {
            self.voice.hush();
            self.spoke();
        }
    }

    /// The AI has nothing to say to it: a film, or other people.
    fn take_as_not_meant(&mut self) {
        let orders = std::mem::take(&mut self.orders);
        if orders > 0
            && let Some(told) = self.last_told.clone()
        {
            (self.last_stray, self.unheeded) = (Some(self.now), Some(told));
            if self.saves {
                self.strays += orders;
                self.is_unsure();
            }
        }
        if let Some(judged) = self.judged.take() {
            self.ears.learn(&judged, false);
            if self.may_replace {
                self.heedless = Some(self.now);
            }
        }
        self.may_replace = false;
        if !self.hearing {
            self.resume();
        }
    }

    fn say_rest(&mut self) {
        self.held.clear();
        let rest = self.sentences.rest();
        self.speak(rest.into_iter().collect());
        if self.state.reply.chars().last().is_some_and(|last| !last.is_whitespace()) {
            self.state.reply.push(' ');
        }
    }

    // What the voice says.

    /// They talk to somebody else, and have not asked for this answer.
    fn is_silent(&self) -> bool {
        self.state.is_aside && !self.was_called
    }

    fn speak(&mut self, sentences: Vec<String>) {
        if self.is_silent() {
            return self.missed.extend(sentences);
        }
        if self.hushed {
            return;
        }
        if self.hearing && !self.talking {
            self.is_late_old |= self.was_asked && !sentences.is_empty();
            self.late.extend(sentences);
        } else {
            self.give(sentences);
        }
    }

    /// The eye itself has something to say.
    fn say_myself(&mut self, sentence: String) {
        if !self.answering {
            self.state.reply = sentence.clone();
        }
        // It is about what the hands have just been told to do.
        let is_called = self.letters.front().is_some_and(|letter| letter.is_called);
        if self.is_silent() && !is_called {
            return;
        }
        if self.hearing {
            self.late.push(sentence);
        } else {
            self.give(vec![sentence]);
        }
    }

    fn give(&mut self, sentences: Vec<String>) {
        if sentences.is_empty() {
            return;
        }
        if !self.is_voice_near() {
            self.voiced.clear();
        }
        self.talking = true;
        sentences.iter().for_each(|sentence| self.voice.say(sentence));
        self.voiced.extend(sentences);
    }

    /// Somebody speaks. Not for long, if nothing comes of it: see `tick`.
    fn pause(&mut self) {
        self.paused = Some(self.now);
        self.voice.pause();
    }

    /// It was not for Eyeline.
    fn resume(&mut self) {
        if self.paused.take().is_some() {
            self.voice.resume();
        }
    }

    fn spoke(&mut self) {
        // Its last sound may have ended just as somebody began. The next answer must not wait for them.
        self.resume();
        self.talking = false;
        self.stopped_talking = Some(self.now);
    }

    fn hush(&mut self) {
        if self.talking {
            self.voice.hush();
            self.spoke();
        }
        self.may_replace = false;
        self.hushed = self.answering;
        self.sentences.rest();
    }

    // What the eye shows.

    fn settle(&mut self) {
        let hears = self.state.hears;
        self.with_hands(|hands| hands.stay_ready(hears));
        self.state.has_learnt = self.reactions.as_ref().is_some_and(Reactions::has_learnt);
        let mine = self.reactions.as_ref().map(Reactions::doing).filter(|doing| !doing.is_empty());
        let is_mine = mine.is_some();
        let its = if self.is_past { "" } else { shown(&self.doing) };
        let doing: String = mine.unwrap_or(its).into();
        let question = self.questions.first().filter(|_| !self.state.works_alone);
        if self.state.question.as_ref() != question {
            self.state.question = question.cloned();
            self.state.question_is_new = question.is_some();
            self.question_appeared = question.map(|_| self.now);
        }
        self.state.mode = self.mode();
        // A word that stands still looks as if nothing went on.
        let thinks = !is_mine && if doing.is_empty() { self.state.mode == Mode::Thinking } else { doing == THINKING };
        self.thinks_since = thinks.then(|| self.thinks_since.unwrap_or(self.now));
        self.state.doing = if thinks && !self.thinks.is_empty() { self.thinks.clone() } else { doing };
        let seconds = self.thinks_since.map_or(0, |since| self.now.duration_since(since).as_secs());
        self.state.thinks_for = if seconds < COUNTS_AFTER { 0 } else { seconds };
        self.shown.level = self.state.level;
        if self.shown != self.state {
            self.shown.clone_from(&self.state);
            self.changes += 1;
        }
    }

    fn mode(&self) -> Mode {
        if self.state.question.is_some() {
            Mode::Asking
        } else if self.talking && self.paused.is_none() {
            Mode::Speaking
        } else if !self.is_free() {
            Mode::Thinking
        } else if !self.awake && self.state.problem.is_none() {
            Mode::Waking
        } else if self.state.hears {
            Mode::Listening
        } else {
            Mode::Muted
        }
    }
}

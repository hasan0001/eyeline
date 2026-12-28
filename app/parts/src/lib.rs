//! What the parts of the eye say to each other. The same contracts as `bar/Sources/BarCore/Parts.swift`.
//!
//! One thread owns the conversation. The other parts do their work on threads of their own and report through `Tell`, which
//! may be called from anywhere and never waits.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

mod name;
mod plain;
pub mod risky;

pub use name::{after_name, calls_by_name};
pub use plain::{is_of_a_word, plain};

pub type Tell<T> = Arc<dyn Fn(T) + Send + Sync>;

/// What the microphone hears.
#[derive(Clone, Debug, PartialEq)]
pub enum Heard {
    /// How loud it is now, 0 to 1. About 20 times a second.
    Level(f32),
    /// The sentence so far. Later ones replace it.
    Words(String),
    /// The person has finished speaking: the whole of what they said.
    Said(String),
    /// The same, but so short and unclear that nothing may be done at once for it. The AI can make something of it, or ask.
    Guess(String),
    /// Somebody begins to speak, or goes on after a breath. There are no words yet.
    Begins,
    /// A short breath. These are all the words so far.
    Breath(String),
    /// A pause in which the sentence could have ended.
    Pause(String),
    /// Listening ended by itself, with the reason for the person to read.
    Failed(String),
    /// They have found out by themselves whose voice is that of the person, and follow only that among others from now on.
    KnowsOwner,
}

pub trait Ears {
    fn open(&mut self);
    fn close(&mut self);
    /// Whether this sentence was for Eyeline, or somebody else's in the room. So they learn whom to listen to.
    fn learn(&mut self, sentence: &str, was_for_eyeline: bool);
    /// They have learnt the voice of the person, and follow only that among others. Later, `Heard::KnowsOwner` says so.
    fn knows_owner(&self) -> bool {
        false
    }
    /// The person's own switch: from now on everybody is heard, or again only the voice that they know.
    fn set_hears_anybody(&mut self, _on: bool) {}
}

pub trait Voice {
    /// Say this after what is still waiting to be said. When all has been said, it tells so, but not after `hush`.
    fn say(&mut self, sentence: &str);
    /// Stop in the middle of the word and forget the rest.
    fn hush(&mut self);
    /// Be silent in the middle of the word, until `resume` goes on with it or `hush` forgets it.
    fn pause(&mut self);
    fn resume(&mut self);
}

/// What the AI does. In JSON, a line each, this is also what the program `eyeline-mind` writes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Thought {
    /// It is there and can be spoken to.
    Ready,
    /// The next piece of its answer, in the middle of a word or not.
    Saying(String),
    /// What it does now, in the words in which every AI tells of it: "Clicking". After a line break comes how this AI calls it,
    /// see `known` and `shown`. "Thinking" with such words is no step: it only says what it is thinking about.
    Doing(String),
    /// It wants to do something that needs the person's yes.
    Asks {
        id: String,
        what: String,
    },
    AskedNoMore(String),
    /// Everything that goes on in the background now.
    Background(Vec<Task>),
    /// The order is carried out, and the person has just been told so. It only looks in silence whether all is well: this answer
    /// goes on until `Done`, but nobody waits for it any more.
    Settled,
    /// It has finished this answer.
    Done,
    /// It cannot go on, with the reason for the person to read. `Order::Start` tries again.
    Failed(String),
    /// It cannot go on because the person is signed out of it. `Order::SignIn` opens the page where they sign in.
    SignedOut,
    /// The answer to `Order::SignIn`: whether they have signed in. `Order::Start` is still needed.
    SignedIn(bool),
    /// What they pay for. It comes before the first answer. None when their program does not know it, as with a key.
    Account(Option<Account>),
    /// How full the person's plan is, when their program tells it. Everything that uses the plan counts, not only the eye.
    Plan(Vec<Window>),
    /// How much of it was Eyeline itself. None where nobody knows it.
    Share(Option<Share>),
    /// The answer to `Order::Hold`. False when it is busy or cannot wait: then it must not be told anything early.
    Holds(bool),
    /// Something was done before `Order::Release`, see `Order::Harmless`. What they say now goes on with that.
    WentOut,
}

/// Of what `Thought::Doing` says, the words that are the same for every AI.
pub fn known(doing: &str) -> &str {
    doing.split_once('\n').map_or(doing, |(known, _)| known)
}

/// Of what `Thought::Doing` says, the words that the person reads.
pub fn shown(doing: &str) -> &str {
    doing.split_once('\n').map_or(doing, |(_, shown)| shown)
}

/// How every AI says that it is thinking.
pub const THINKING: &str = "Thinking";

impl Thought {
    /// It belongs to one answer, and says nothing about the AI itself or its other tasks.
    pub fn is_of_answer(&self) -> bool {
        match self {
            Thought::Saying(_)
            | Thought::Doing(_)
            | Thought::Asks { .. }
            | Thought::AskedNoMore(_)
            | Thought::Settled
            | Thought::Done => true,
            Thought::Ready
            | Thought::Background(_)
            | Thought::Failed(_)
            | Thought::SignedOut
            | Thought::SignedIn(_)
            | Thought::Account(_)
            | Thought::Plan(_)
            | Thought::Share(_)
            | Thought::Holds(_)
            | Thought::WentOut => false,
        }
    }
}

/// The person's own choice, when the small model does the talk, and all else, instead of the chosen one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Saving {
    /// With a small plan always, and with a large one when it gets full.
    #[default]
    Automatic,
    Never,
    Always,
}

/// What the person pays for, as their AI's own program tells it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    /// "ChatGPT Plus"
    pub name: String,
    /// A talk with a large model would use it up within the hour.
    pub is_small: bool,
}

/// Whether the person is signed out of their AI.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SignIn {
    #[default]
    No,
    Needed,
    /// The page is open in their browser.
    Waiting,
}

/// A time for which a plan holds, and how much of it is used.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Window {
    /// 5, or 168 for a week.
    pub hours: u32,
    /// In percent.
    pub used: f64,
    /// When it is free again, in seconds since 1970.
    pub until: Option<u64>,
}

/// About how much of one week of the person's plan Eyeline itself has used, in percent, reckoned from its own tokens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Share {
    pub today: f64,
    /// Today and the six days before.
    pub week: f64,
}

/// Something that goes on in the background while the AI talks and works on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    pub id: String,
    /// For the person: "Write to Kim".
    pub name: String,
}

/// What an AI is told. In JSON, a line each, this is also what the program `eyeline-mind` reads.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Order {
    Start,
    /// Also while it is still busy: then it hears this in the middle of its work. `picture` is a JPEG in base64, or missing
    /// when the screen has not changed since the last one.
    Tell {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        picture: Option<String>,
    },
    Answer {
        id: String,
        allow: bool,
    },
    /// Stop what it does now, also what waits for `Release`. Nothing more comes from that answer but `Done`, at once.
    Interrupt,
    /// They have said stop, and not only gone on with their sentence: nobody wants any more what was ready before that.
    Forget,
    /// End the task in the background with this id, and let everything else go on.
    StopTask(String),
    /// From now on it may think, look and answer, but its hands wait for `Release`: the person may not have finished.
    Hold,
    /// The person speaks while it works: what its hands want to do next waits for `Release`. It says nothing to this.
    Wait,
    Release,
    /// They have been silent for a moment, and their words lack nothing. While its hands wait, what does no harm and is easily taken back
    /// goes out all the same: a page is opened, a link is pressed. False: they speak again. `Hold`, `Wait` and `Release` end it too.
    Harmless(bool),
    /// The person's own switch "Work without asking".
    WorksAlone(bool),
    /// The small model does the talk, or again the chosen one. It counts from the next sentence on.
    SavesUsage(bool),
    /// Open the page of this AI in the person's browser, where they sign in, or only approve it if they are signed in there.
    /// `Thought::SignedIn` tells how it has ended.
    SignIn,
    /// They have thought better of it. Nothing more comes of `SignIn`.
    CancelSignIn,
}

/// An AI program that the person already uses, with their own login.
pub trait Mind {
    fn order(&mut self, order: Order);
}

/// An AI that Eyeline can use, as `eyeline-mind list` writes it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Provider {
    /// "claude", "codex", "opencode". It stays the same for ever, because it is kept in the settings.
    pub id: String,
    /// For the person: "Claude", "ChatGPT", "OpenCode".
    pub name: String,
    /// Its program is on this computer.
    pub installed: bool,
    /// Where one gets it.
    pub site: String,
    /// What to do to log in, in one plain sentence.
    pub login: String,
    /// The first one is used when nothing is chosen.
    pub models: Vec<Model>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Model {
    /// What its program calls it. Empty: whatever is set in that program.
    pub id: String,
    /// For the person: "Opus 5.6".
    pub name: String,
}

/// `~/.eyeline/eye.json`, the same on every system. What is missing has its default.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choices {
    /// None: the person has not chosen yet, and is asked.
    pub provider: Option<String>,
    /// The chosen model of each provider.
    pub models: BTreeMap<String, String>,
    pub voice: Option<String>,
    pub works_alone: bool,
    /// Under a name of its own. Before there was `Automatic`, "saving" was "never" without anybody having chosen it.
    #[serde(rename = "save_usage")]
    pub saving: Saving,
    /// Follow every voice, also when the ears know that of the person.
    pub hears_anybody: bool,
    /// Where the eye is, from the top left of its screen, in points.
    pub place: Option<(f64, f64)>,
}

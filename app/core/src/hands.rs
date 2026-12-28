//! What the eye can see and do on this computer by itself. Slow answers come back to the conversation as `News`.

use parts::risky::{is_risky, sends};
use serde::Deserialize;
use serde_json::Value;
use std::sync::Arc;
use std::time::Duration;

/// One thing on the screen that can be clicked. `x` and `y` are its middle, in pixels of the picture that the AI sees.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Thing {
    pub id: u64,
    /// "button", "link", "tab", "field" and so on.
    pub role: String,
    pub label: String,
    #[serde(default)]
    pub value: Option<String>,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub enabled: bool,
    pub focused: bool,
}

impl Thing {
    /// What it does cannot be taken back, or others see it. Eyes alone are not enough for that: a webcam can take them to look at
    /// this one when they look at the one beside it.
    pub fn is_risky(&self) -> bool {
        is_risky(&self.label) || sends(&self.label)
    }
}

/// How large a picture is, in its pixels.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct Extent {
    pub w: f64,
    pub h: f64,
}

/// What can be clicked in the app in front.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Things {
    /// By a name that the AI can give to `act`.
    #[serde(default)]
    pub app: String,
    pub elements: Vec<Thing>,
    /// How large the picture is in whose pixels they are. An older engine does not say.
    #[serde(default)]
    pub picture: Option<Extent>,
    /// The app was so slow that there may be more.
    #[serde(default)]
    pub partial: bool,
}

/// One thing that the AI did with its hands, as the engine tells it. Never the text that it typed.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Handled {
    /// "click", "key", "type" and so on.
    pub doing: String,
    pub app: String,
    /// What was clicked, when it has a name.
    pub role: Option<String>,
    pub label: Option<String>,
    pub key: Option<String>,
    pub modifiers: Vec<String>,
    pub worked: bool,
}

/// What the engine knows of an order. Without steps it does not know it, and the AI gets it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Known {
    /// It could become one that it knows with the next words.
    pub more: bool,
    /// As the engine takes them, all at once.
    pub steps: Vec<Value>,
    /// "Opening Ads", for the eye to show.
    pub doing: String,
    /// "opened the folder Ads", for the AI. Empty when nothing was left to do.
    pub done: String,
    /// The words at the end that these steps do not deal with.
    pub rest: String,
    /// The engine is to be asked for them, as soon as these steps are done and it can see the next screen.
    pub again: bool,
    /// What helped before with an order like this, in one line for the AI.
    pub hint: Option<String>,
}

/// What the eye can do by itself.
#[derive(Clone, Debug, PartialEq)]
pub enum Deed {
    OpenApp(String),
    OpenFolder(String),
    Click(Thing),
    /// Steps of 40 pixels, positive down.
    Scroll(i32),
    Key {
        key: String,
        held: Vec<String>,
    },
    Type(String),
    /// Those of an order that the engine knows. It checks each of them before the next one.
    Steps(Vec<Value>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Done,
    /// The person has not allowed it, or is busy there. The reason is for them to hear.
    Refused(String),
    /// It did not work. The AI may find another way.
    Failed(String),
}

/// What a "stop" ends at once, also in the middle of a click or a text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Halt {
    /// What the person and the AI talk about. The tasks in the background go on.
    Talk,
    Everything,
    /// The task with this id.
    Task(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Folder {
    pub path: String,
    /// When it was used last. A later time is a greater number, and 0 is not known.
    pub used: u64,
}

/// The screen as the AI gets to see it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sight {
    /// A JPEG in base64.
    Picture(String),
    /// Nothing worth a new picture has changed since the last one.
    Same,
    /// It cannot be seen, with the reason for the person to read.
    Failed(String),
}

pub trait Screen {
    /// It will be needed in a moment.
    fn warm(&mut self);
    /// The answer is `News::Seen`. It is asked again only after that.
    fn look(&mut self);
    /// The AI has not seen the last picture, or no longer knows it. The next one is a whole one again.
    fn forget(&mut self);
}

/// Does simple things on the screen at once, without the AI.
pub trait Hands {
    /// The apps on this computer, by name. It is the same `Arc` as long as they are the same.
    fn apps(&mut self) -> Arc<Vec<String>>;
    /// The app in front, by the name that `act` takes.
    fn front(&mut self) -> Option<String>;
    /// Somebody may speak at any time, or no longer. The app in front gets ready to be looked at.
    fn stay_ready(&mut self, on: bool);
    /// Somebody begins to speak.
    fn get_ready(&mut self);
    /// What can be clicked now. The answer is `News::Things` with the same `id`. It costs the app in front some work, so it is
    /// only for somebody who speaks of it.
    fn look(&mut self, id: u64);
    /// The same for an app by its name, whether it is in front or not.
    fn look_in(&mut self, id: u64, app: &str);
    /// The folders with this name, the likeliest first. The answer is `News::Folders`.
    fn folders(&mut self, name: &str);
    /// `app` is where it is meant to happen. The answer is `News::Acted` with the same `id`.
    fn act(&mut self, id: u64, deed: &Deed, app: Option<&str>);
    /// What the AI has done in this time up to now, but not its helpers in the background. The answer is `News::Handled` with the
    /// same `id`.
    fn handled(&mut self, id: u64, within: Duration);
    /// Whether the engine knows this order, for the app `front`. It does nothing yet. `is_over`: no more words come. The answer
    /// is `News::Known` with the same `id`, also when nobody knows.
    fn order(&mut self, id: u64, text: &str, front: Option<&str>, is_over: bool);
    /// The first step of what they are still saying, if nothing that comes can change it. It does nothing yet. The answer is
    /// `News::Known` as well, without steps when nothing is clear.
    fn clear_step(&mut self, id: u64, text: &str, front: Option<&str>);
    /// The AI has carried out this order and said `reply` at the end, and nobody has objected. The engine may do it alone the
    /// next time.
    fn learn(&mut self, text: &str, reply: &str);
    /// What the engine has just done alone or learnt was not what the person wanted. `all`: it forgets everything that it has
    /// learnt.
    fn wrong(&mut self, all: bool);
    /// The engine has learnt something that the person can want forgotten.
    fn has_learnt(&self) -> bool;
    /// Nobody waits for this any more. What of it can still be ended ends.
    fn leave(&mut self, id: u64);
    /// From now on nothing more is done, by nobody, until `lift`. Halts and lifts take effect in their order.
    fn halt(&mut self, what: Halt);
    /// The person has said something new, so the hands may move again. A single task stays halted. The answer is `News::Lifted`
    /// with the same `id`.
    fn lift(&mut self, id: u64);
    /// What the AI does for the sentence before ends at once, also in the middle of a long wait, and what comes next may move the
    /// hands. The tasks in the background go on. It takes its turn among the halts and lifts, and the answer is that of a `lift`.
    fn break_off(&mut self, id: u64);
    /// The person has begun to speak to the eye, or still does. What only watches the screen for the AI ends with that.
    fn they_speak(&mut self);
}

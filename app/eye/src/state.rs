//! What the eye shows, and what the person does with it. This is all that the windows know of the rest of the program:
//! `News` comes in, `Act`s go out.

use crate::hand::Hand;
use eye_core::{Thing, Things};
use eye_gaze::service;
use parts::{Provider, Saving, SignIn, Task};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Mode {
    /// The AI is being started.
    #[default]
    Waking,
    /// The microphone is off.
    Muted,
    Listening,
    Thinking,
    Speaking,
    /// It waits for the person's yes or no to `question`.
    Asking,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    pub id: String,
    pub text: String,
}

/// An AI by its id and its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Other {
    pub id: String,
    pub name: String,
}

/// The same as `BarState` in `bar/Sources/BarCore`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub mode: Mode,
    /// The microphone is on. It can be on in every mode but `Muted`.
    pub hears: bool,
    /// 0 to 1.
    pub level: f32,
    /// What the person says or said last.
    pub heard: String,
    /// What the AI says or said last.
    pub reply: String,
    /// What the AI does now, or empty.
    pub doing: String,
    /// For so many seconds it has been thinking, as soon as that is worth telling. Else 0.
    pub thinks_for: u64,
    pub question: Option<Question>,
    /// The person's switch "Work without asking": every question of the AI is answered with yes.
    pub works_alone: bool,
    /// How much they have used it, and how full their plan is, in lines.
    pub usage: Vec<String>,
    /// How full the week is, in few words, or empty.
    pub week: String,
    /// When the small model does the talk. None when Eyeline knows no small one of this AI.
    pub saving: Option<Saving>,
    /// The person talks to somebody else, and only what is said to its name counts.
    pub is_aside: bool,
    /// And that is because another program has the microphone too, as in a call.
    pub is_in_call: bool,
    /// Something was just said that did not sound as if it was for Eyeline. They can say its name.
    pub is_unsure: bool,
    /// The ears have learnt the voice of the person.
    pub knows_owner: bool,
    /// It knows how some of the person's own words were carried out, and does it without the AI.
    pub has_learnt: bool,
    /// Whether the engine may click and type. None: not known, there is no engine.
    pub may_click: Option<bool>,
    /// What goes on in the background.
    pub tasks: Vec<Task>,
    /// What went wrong, for the person to read.
    pub problem: Option<String>,
    /// Whether the problem is that they are signed out of their AI.
    pub sign_in: SignIn,
    /// Then there may be another one that they are signed in to, which can go on at once.
    pub other: Option<Box<Other>>,
    /// The AI that answers: "Claude".
    pub mind: String,
}

/// What the windows are told.
#[derive(Clone, Debug, PartialEq)]
pub enum News {
    State(State),
    /// What Eyeline's hand does on the screen. None: there is no engine any more.
    Hand(Option<Hand>),
    /// The AIs that there are, some of them on this computer.
    Providers(Vec<Provider>),
    /// What the camera sees of the person's eyes.
    Eyes(service::News),
    /// The answer to `Act::LookAround` with the same number. None: that cannot be known.
    Around {
        id: u64,
        things: Option<Things>,
    },
    /// The person has pressed Esc while the screen was dark, wherever the keyboard was.
    Escape,
    /// A screen has come, gone or changed, or the system looks different now.
    Surroundings,
    /// Somebody has started Eyeline again, although it is open.
    Again,
}

/// What the person does.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    ToggleMicrophone,
    /// Typed instead of spoken.
    Send(String),
    Answer {
        id: String,
        allow: bool,
    },
    WorksAlone(bool),
    /// When the small model does the talk.
    Save(Saving),
    /// The menu is open, and since something was last said a week or a day may have ended.
    Reckon,
    /// From now on listen only to its name, or to everything again.
    Aside(bool),
    /// Follow every voice, or only the one that the ears know.
    HearsAnybody(bool),
    /// The engine may click and type from now on, or not any more. Only the person's own hand brings this about, never the
    /// engine and never a key.
    MayClick(bool),
    /// Stop speaking and stop what the AI does now.
    Stop,
    /// End this task in the background, and let everything else go on.
    StopTask(String),
    /// Forget how the person's own words were carried out.
    ForgetHabits,
    /// Start the AI again after a problem.
    Retry,
    /// Open the page of the AI where they sign in.
    SignIn,
    CancelSignIn,
    /// Use this AI and this model from now on. An empty model is the one that is set in its program.
    Use {
        provider: String,
        model: String,
    },
    /// Speak with this voice from now on.
    Speak(String),
    /// For the part that sees the person's eyes.
    Eyes(service::Order),
    /// Find out what can be clicked in the app in front. `News::Around` answers.
    LookAround(u64),
    /// Their eyes rest on this now, or on nothing that can be clicked.
    LooksAt(Option<Thing>),
    /// They have clicked it with their eyes.
    Press(Thing),
    Quit,
}

/// What the eye does. Its lids and pupil tell it, also without colour and without motion.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Face {
    /// Half open: the AI is being started, or it waits for its name.
    #[default]
    Drowsy,
    /// Closed: the microphone is off, whatever else goes on.
    Closed,
    /// Looks at you: it hears you.
    Open,
    /// Looks aside: it has understood something and works on it.
    Works,
    /// Is a voice.
    Speaks,
    Asks,
    Troubled,
}

/// All that the orb shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Orb {
    pub face: Face,
    /// Teal, not grey.
    pub is_lit: bool,
    /// It works without asking.
    pub is_alone: bool,
}

impl Orb {
    pub fn new(state: &State) -> Orb {
        let works = state.mode == Mode::Thinking || !state.doing.is_empty();
        let face = if state.problem.is_some() {
            Face::Troubled
        } else if state.mode == Mode::Asking && !state.works_alone {
            Face::Asks
        } else if state.mode == Mode::Waking {
            Face::Drowsy
        } else if !state.hears {
            Face::Closed
        } else if state.mode == Mode::Speaking {
            Face::Speaks
        } else if state.is_aside && !works && state.mode != Mode::Asking {
            // It waits for its name.
            Face::Drowsy
        } else if works || state.mode == Mode::Asking {
            // What it does can begin while the person still speaks.
            Face::Works
        } else {
            Face::Open
        };
        let is_lit = match face {
            Face::Drowsy | Face::Troubled => false,
            Face::Closed => works || state.mode == Mode::Speaking,
            _ => true,
        };
        Orb { face, is_lit, is_alone: state.works_alone }
    }
}

/// How loud it is in steps, so that a quiet room moves nothing.
pub fn loudness(level: f32) -> f32 {
    const STEPS: f32 = 4.0;
    (((level - 0.1) / 0.5).clamp(0.0, 1.0) * STEPS).round() / STEPS
}

/// The word or two in the pill.
#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    pub text: String,
    /// There is something to stop.
    pub stops: bool,
    /// It counts the tasks. A click shows what they are.
    pub lists: bool,
}

impl Status {
    /// None while there is nothing to say. `is_news`: what it listens to has just been switched, or the AI has just come.
    pub fn new(state: &State, is_news: bool) -> Option<Status> {
        if state.problem.is_some() || (state.mode == Mode::Asking && !state.works_alone) {
            return None;
        }
        let says = |text: &str, stops| Some(Status { text: text.trim_end().to_string(), stops, lists: false });
        let thinks_for = if state.thinks_for == 0 { String::new() } else { format!(" {} s", state.thinks_for) };
        if !state.doing.is_empty() {
            return says(&(state.doing.clone() + &thinks_for), true);
        }
        match state.mode {
            Mode::Waking => says(&format!("Starting {}", state.mind), false),
            Mode::Thinking | Mode::Asking => says(&format!("Thinking{thinks_for}"), true),
            Mode::Speaking => says("Speaking", true),
            Mode::Muted if is_news => says("Muted", false),
            Mode::Listening if is_news && state.is_in_call => says("In a call: say “Eyeline”", false),
            Mode::Listening if is_news && state.is_aside => says("Say “Eyeline”", false),
            Mode::Listening if state.is_unsure => says("Say “Eyeline” first", false),
            Mode::Listening if is_news => says("Listening", false),
            Mode::Muted | Mode::Listening => {
                let text = match state.tasks.len() {
                    0 => return None,
                    1 => "1 task".into(),
                    tasks => format!("{tasks} tasks"),
                };
                Some(Status { text, stops: false, lists: true })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listening(set: impl FnOnce(&mut State)) -> State {
        let mut state = State { mode: Mode::Listening, hears: true, mind: "Claude".into(), ..State::default() };
        set(&mut state);
        state
    }

    #[test]
    fn a_quiet_room_moves_nothing() {
        assert_eq!(loudness(0.05), 0.0);
        assert_eq!(loudness(0.02), loudness(0.08));
        assert!(loudness(0.3) > 0.0);
        assert_eq!(loudness(1.0), 1.0);
    }

    #[test]
    fn the_eye_tells_what_goes_on() {
        let face = |set: fn(&mut State)| Orb::new(&listening(set)).face;
        assert_eq!(face(|s| s.mode = Mode::Waking), Face::Drowsy);
        assert_eq!(face(|_| ()), Face::Open);
        assert_eq!(face(|s| (s.mode, s.hears) = (Mode::Muted, false)), Face::Closed);
        assert_eq!(face(|s| s.mode = Mode::Thinking), Face::Works);
        assert_eq!(face(|s| s.mode = Mode::Speaking), Face::Speaks);
        assert_eq!(face(|s| s.mode = Mode::Asking), Face::Asks);
        assert_eq!(face(|s| s.problem = Some("No connection".into())), Face::Troubled);
        // The person must always see that it does not hear them.
        assert_eq!(face(|s| (s.mode, s.hears) = (Mode::Speaking, false)), Face::Closed);
        // It has understood something before the person has finished.
        assert_eq!(face(|s| s.doing = "Opening Notes".into()), Face::Works);
        // It waits for its name, but its work goes on.
        assert_eq!(face(|s| s.is_aside = true), Face::Drowsy);
        assert_eq!(face(|s| (s.is_aside, s.mode) = (true, Mode::Thinking)), Face::Works);
        assert_eq!(face(|s| (s.is_aside, s.mode, s.hears) = (true, Mode::Muted, false)), Face::Closed);
        // Nobody is asked.
        assert_eq!(face(|s| (s.mode, s.works_alone) = (Mode::Asking, true)), Face::Works);
    }

    #[test]
    fn the_pill_says_a_word_or_two() {
        let status = |is_news, set: fn(&mut State)| {
            Status::new(&listening(set), is_news).map(|status| (status.text, status.stops))
        };
        let says = |text: &str, stops| Some((text.to_string(), stops));
        assert_eq!(status(false, |_| ()), None);
        assert_eq!(status(true, |_| ()), says("Listening", false));
        assert_eq!(status(true, |s| s.mode = Mode::Muted), says("Muted", false));
        assert_eq!(status(true, |s| s.is_aside = true), says("Say “Eyeline”", false));
        assert_eq!(status(false, |s| s.is_aside = true), None);
        assert_eq!(status(false, |s| s.is_unsure = true), says("Say “Eyeline” first", false));
        assert_eq!(status(true, |s| s.is_unsure = true), says("Say “Eyeline” first", false));
        assert_eq!(status(false, |s| (s.is_unsure, s.mode) = (true, Mode::Thinking)), says("Thinking", true));
        let in_call = |s: &mut State| (s.is_aside, s.is_in_call) = (true, true);
        assert_eq!(status(true, in_call), says("In a call: say “Eyeline”", false));
        assert_eq!(status(false, in_call), None);
        assert_eq!(status(false, |s| s.mode = Mode::Waking), says("Starting Claude", false));
        assert_eq!(status(false, |s| (s.mode, s.mind) = (Mode::Waking, "".into())), says("Starting", false));
        assert_eq!(status(false, |s| s.mode = Mode::Thinking), says("Thinking", true));
        assert_eq!(status(false, |s| (s.mode, s.thinks_for) = (Mode::Thinking, 12)), says("Thinking 12 s", true));
        let at = |s: &mut State| (s.doing, s.thinks_for) = ("Checking the board".into(), 5);
        assert_eq!(status(false, at), says("Checking the board 5 s", true));
        assert_eq!(status(false, |s| s.doing = "Opening Notes".into()), says("Opening Notes", true));
        assert_eq!(status(false, |s| s.mode = Mode::Speaking), says("Speaking", true));
        fn task() -> Task {
            Task { id: "1".into(), name: "Write to Kim".into() }
        }
        assert_eq!(status(false, |s| s.tasks = vec![task()]), says("1 task", false));
        assert_eq!(status(false, |s| s.tasks = vec![task(), task()]), says("2 tasks", false));
        // The card says it.
        assert_eq!(status(false, |s| s.mode = Mode::Asking), None);
        assert_eq!(status(false, |s| s.problem = Some("No connection".into())), None);
    }
}

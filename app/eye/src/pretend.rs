//! `eyeline-eye --try FOLDER`: the eye without an AI, a microphone or a voice, to see how it looks and feels. Whatever one
//! types is answered with a few sentences. "ask" brings a question, "fail" a problem, "out" a login, "point" Eyeline's own
//! pointer. Clicking with the eyes has eyes of its own there: see `pretend_eyes`.

use crate::hand::{Doing, Hand};
use crate::pretend_eyes;
use crate::state::{Act, Mode, News, Other, Question, State};
use parts::{SignIn, Task, Tell};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

const REPLY: [&str; 3] = [
    "This is only a try, there is no AI behind it. ",
    "The words come sentence by sentence, as they are spoken. ",
    "Press the button in the pill to stop me.",
];

#[derive(Default)]
struct Play {
    state: State,
    /// Counts what the person does. Whatever was going on before ends when it changes.
    act: u64,
    hands: u64,
}

/// The way to tell it what the person does.
pub fn start(tell: Tell<News>) -> Box<dyn FnMut(Act)> {
    let play = Arc::new(Mutex::new(Play::default()));
    begin(&play, &tell, wake);
    let told = tell.clone();
    let eyes = pretend_eyes::open(Arc::new(move |news| told(News::Eyes(news))));
    Box::new(move |act| match act {
        Act::Eyes(order) => drop(eyes.send(order)),
        Act::LookAround(id) => tell(News::Around { id, things: Some(pretend_eyes::things()) }),
        Act::LooksAt(_) => {}
        Act::Press(thing) => begin(&play, &tell, move |stage| {
            stage.set(|state| state.doing = format!("Clicking {}", thing.label))?;
            stage.wait(1_200)?;
            stage.set(rest)
        }),
        Act::ToggleMicrophone => set(&play, &tell, |state| {
            (state.hears, state.is_aside) = (!state.hears, false);
            rest(state);
        }),
        Act::WorksAlone(on) => set(&play, &tell, |state| state.works_alone = on),
        Act::Save(saving) => set(&play, &tell, |state| state.saving = Some(saving)),
        Act::Reckon => {}
        Act::Aside(on) => set(&play, &tell, |state| state.is_aside = on),
        Act::HearsAnybody(_) => {}
        Act::ForgetHabits => set(&play, &tell, |state| state.has_learnt = false),
        Act::MayClick(yes) => set(&play, &tell, |state| state.may_click = Some(yes)),
        Act::Send(text) => begin(&play, &tell, move |stage| answer(stage, &text)),
        Act::Answer { allow, .. } => begin(&play, &tell, move |stage| {
            stage.set(|state| state.question = None)?;
            stage.say(&[if allow { "Then I do it." } else { "Then I leave it." }])
        }),
        Act::StopTask(id) => set(&play, &tell, |state| state.tasks.retain(|task| task.id != id)),
        Act::Stop => begin(&play, &tell, |stage| stage.set(rest)),
        Act::Retry => begin(&play, &tell, wake),
        Act::SignIn => begin(&play, &tell, |stage| {
            let approve = "Approve it on the page in your browser. Then I go on by myself.";
            stage.set(|state| (state.sign_in, state.problem) = (SignIn::Waiting, Some(approve.into())))?;
            stage.wait(4_000)?;
            wake(stage)
        }),
        Act::CancelSignIn => begin(&play, &tell, sign_out),
        Act::Use { provider, .. } => begin(&play, &tell, move |stage| {
            stage.set(|state| state.mind = provider)?;
            wake(stage)
        }),
        Act::Speak(_) => begin(&play, &tell, |stage| stage.say(&["This is how I sound, if I could speak."])),
        Act::Quit => {}
    })
}

/// Nothing goes on any more.
fn rest(state: &mut State) {
    (state.doing, state.question, state.problem) = (String::new(), None, None);
    state.sign_in = SignIn::No;
    state.mode = if state.hears { Mode::Listening } else { Mode::Muted };
}

fn set(play: &Mutex<Play>, tell: &Tell<News>, set: impl FnOnce(&mut State)) {
    let mut play = play.lock().unwrap_or_else(PoisonError::into_inner);
    set(&mut play.state);
    tell(News::State(play.state.clone()));
}

/// Plays this on a thread of its own, until the person does something else.
fn begin(play: &Arc<Mutex<Play>>, tell: &Tell<News>, what: impl FnOnce(&Stage) -> Option<()> + Send + 'static) {
    let act = {
        let mut play = play.lock().unwrap_or_else(PoisonError::into_inner);
        play.act += 1;
        play.act
    };
    let stage = Stage { play: play.clone(), tell: tell.clone(), act };
    std::thread::spawn(move || what(&stage));
}

struct Stage {
    play: Arc<Mutex<Play>>,
    tell: Tell<News>,
    act: u64,
}

impl Stage {
    /// None when the person has done something else meanwhile.
    fn set(&self, set: impl FnOnce(&mut State)) -> Option<()> {
        let mut play = self.play.lock().unwrap_or_else(PoisonError::into_inner);
        if play.act != self.act {
            return None;
        }
        set(&mut play.state);
        (self.tell)(News::State(play.state.clone()));
        Some(())
    }

    fn wait(&self, time: u64) -> Option<()> {
        std::thread::sleep(Duration::from_millis(time));
        self.set(|_| ())
    }

    fn say(&self, sentences: &[&str]) -> Option<()> {
        self.set(|state| (state.mode, state.doing, state.reply) = (Mode::Speaking, String::new(), String::new()))?;
        for sentence in sentences {
            self.set(|state| state.reply.push_str(sentence))?;
            self.wait(40 * sentence.len() as u64)?;
        }
        self.set(rest)
    }

    fn point(&self, x: f64, doing: Doing) -> Option<()> {
        {
            let mut play = self.play.lock().unwrap_or_else(PoisonError::into_inner);
            play.hands += 1;
            (self.tell)(News::Hand(Some(Hand { seq: play.hands, place: Some((x, 420.0)), doing })));
        }
        self.wait(700)
    }
}

fn wake(stage: &Stage) -> Option<()> {
    stage.set(|state| {
        (state.mode, state.problem, state.sign_in) = (Mode::Waking, None, SignIn::No);
        if state.mind.is_empty() {
            state.mind = "the AI".into();
        }
        (state.may_click, state.knows_owner) = (state.may_click.or(Some(false)), true);
    })?;
    stage.wait(900)?;
    stage.set(|state| (state.mode, state.hears) = (Mode::Listening, true))
}

fn sign_out(stage: &Stage) -> Option<()> {
    let other = Other { id: "codex".into(), name: "ChatGPT".into() };
    stage.set(|state| {
        (state.mind, state.problem) = ("Claude".into(), Some("You are signed out of Claude.".into()));
        (state.mode, state.sign_in, state.other) = (Mode::Listening, SignIn::Needed, Some(other.into()));
    })
}

fn answer(stage: &Stage, text: &str) -> Option<()> {
    stage.set(|state| (state.mode, state.heard) = (Mode::Thinking, text.into()))?;
    stage.wait(700)?;
    let has = |word| text.to_lowercase().contains(word);
    if has("ask") {
        let text = "Claude wants to delete the folder \"Old invoices\" with 214 files.".into();
        return stage.set(|state| {
            (state.mode, state.question) = (Mode::Asking, Some(Question { id: "1".into(), text }));
        });
    }
    if has("fail") {
        let problem = "Claude cannot be reached. Check the internet connection.";
        return stage.set(|state| {
            (state.mode, state.problem) =
                (if state.hears { Mode::Listening } else { Mode::Muted }, Some(problem.into()));
        });
    }
    if has("out") {
        return sign_out(stage);
    }
    if has("task") {
        let task = |id: &str, name: &str| Task { id: id.into(), name: name.into() };
        let tasks = vec![task("1", "Write to Kim"), task("2", "Waiting until Studio says “Render complete”")];
        return stage.set(|state| {
            state.tasks = tasks;
            rest(state);
        });
    }
    if has("point") {
        for (at, doing) in
            [Doing::Click, Doing::Type, Doing::Scroll, Doing::Key, Doing::Drag, Doing::Open].into_iter().enumerate()
        {
            stage.point(400.0 + 60.0 * at as f64, doing)?;
        }
    }
    stage.set(|state| state.doing = "Looking".into())?;
    stage.wait(900)?;
    stage.say(&REPLY)
}

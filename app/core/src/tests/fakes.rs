//! A person at the eye, with stand-ins for everything else and a clock that only the test moves.

use crate::{
    Conversation, Deed, Folder, Halt, Handled, Hands, Known, News, Outcome, Parts, Screen, Sight, System, Thing, Things,
};
use parts::{Ears, Heard, Mind, Order, Task, Thought, Voice};
use std::cell::{Ref, RefCell, RefMut};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub fn ms(count: u64) -> Duration {
    Duration::from_millis(count)
}

pub fn text(text: &str) -> String {
    text.into()
}

pub fn picture(name: &str) -> Sight {
    Sight::Picture(name.into())
}

/// Everything outside of the conversation: what the parts were asked, how they answer, and what is still on its way.
pub struct Outside {
    pub now: Instant,
    coming: Vec<(Instant, News)>,

    pub ears_open: bool,
    pub ears_opened: u32,
    pub ears_refusal: Option<String>,
    pub learned: Vec<String>,
    pub hears_anybody: bool,
    pub knows_owner: bool,

    pub said: Vec<String>,
    pub hushes: u32,
    pub is_paused: bool,
    pub pauses: u32,

    pub told: Vec<(String, Option<String>)>,
    pub answers: Vec<String>,
    pub starts: u32,
    /// How often the page to sign in was opened, and closed before anybody answered it.
    pub pages: u32,
    pub pages_closed: u32,
    pub interrupts: u32,
    pub forgets: u32,
    /// The small model does the talk.
    pub saves: bool,
    /// Whether its hands were told to wait, or to go on.
    pub hands_wait: Vec<bool>,
    /// Whether what does no harm may go out before the end of the sentence.
    pub lets_harmless: Vec<bool>,
    /// The tasks in the background that the AI was told to end.
    pub stopped: Vec<String>,
    pub releases: u32,
    pub mind_runs: bool,
    pub mind_refusal: Option<String>,
    pub mind_works_alone: bool,
    /// It can begin before a sentence is over.
    pub can_hold: bool,
    pub is_holding: bool,
    /// So long the mind takes to answer an interruption or a hold.
    pub mind_takes: Duration,

    pub views: VecDeque<Sight>,
    /// For the next picture only.
    pub look_takes: Duration,
    pub warmed: u32,
    pub forgotten: u32,

    pub apps: Arc<Vec<String>>,
    pub front: Option<String>,
    pub things: Option<Things>,
    pub things_take: Duration,
    /// What can be used in the apps that are not in front, and which of them were asked for it.
    pub elsewhere: Vec<Things>,
    pub looked_in: Vec<String>,
    pub folders: Vec<Folder>,
    pub outcome: Outcome,
    pub act_takes: Duration,
    pub did: Vec<Deed>,
    /// What can be clicked after something was typed.
    pub things_once_typed: Option<Things>,
    pub did_in: Vec<Option<String>>,
    pub left: Vec<u64>,
    pub looks: u32,
    pub stays_ready: bool,
    pub times_ready: u32,
    /// What the AI did, as the engine would tell it, how long it takes to tell that, and for which time it was asked last.
    pub used: Vec<Handled>,
    pub using_takes: Duration,
    pub used_within: Option<Duration>,
    /// Stops, lifts, what was done and what the AI was told, in their order.
    pub order: Vec<String>,
    pub lift_takes: Duration,
    pub lifts: bool,
    /// When the engine was told that they speak.
    pub speaks: Vec<Instant>,

    /// What the engine knows of an order, by its words and whether it is over, and how long it takes to say so.
    pub knows: fn(&str, bool) -> Known,
    /// The first step of what they are still saying.
    pub clear: fn(&str) -> Known,
    pub knowing_takes: Duration,
    /// What the engine was asked and told about orders: "order: open the ads", "over: open the ads", "learn: ... / Done.",
    /// "wrong" and "wrong all".
    pub about_orders: Vec<String>,
    pub asked_in: Vec<Option<String>>,
    pub has_learnt: bool,
}

impl Outside {
    fn new() -> Outside {
        Outside {
            now: Instant::now(),
            coming: Vec::new(),
            ears_open: false,
            ears_opened: 0,
            ears_refusal: None,
            learned: Vec::new(),
            hears_anybody: false,
            knows_owner: false,
            said: Vec::new(),
            hushes: 0,
            is_paused: false,
            pauses: 0,
            told: Vec::new(),
            answers: Vec::new(),
            starts: 0,
            pages: 0,
            pages_closed: 0,
            interrupts: 0,
            forgets: 0,
            saves: false,
            hands_wait: Vec::new(),
            lets_harmless: Vec::new(),
            stopped: Vec::new(),
            releases: 0,
            mind_runs: false,
            mind_refusal: None,
            mind_works_alone: false,
            can_hold: false,
            is_holding: false,
            mind_takes: Duration::ZERO,
            views: VecDeque::new(),
            look_takes: Duration::ZERO,
            warmed: 0,
            forgotten: 0,
            apps: Arc::new(["Notes", "Slack", "Mail"].map(String::from).to_vec()),
            front: Some("com.apple.mail".into()),
            things: Some(Things::default()),
            things_take: Duration::ZERO,
            elsewhere: Vec::new(),
            looked_in: Vec::new(),
            folders: Vec::new(),
            outcome: Outcome::Done,
            act_takes: Duration::ZERO,
            did: Vec::new(),
            things_once_typed: None,
            did_in: Vec::new(),
            left: Vec::new(),
            looks: 0,
            stays_ready: false,
            times_ready: 0,
            used: Vec::new(),
            using_takes: ms(2),
            used_within: None,
            order: Vec::new(),
            lift_takes: Duration::ZERO,
            lifts: true,
            speaks: Vec::new(),
            knows: |_, _| Known::default(),
            clear: |_| Known::default(),
            knowing_takes: Duration::ZERO,
            about_orders: Vec::new(),
            asked_in: Vec::new(),
            has_learnt: false,
        }
    }

    pub fn soon(&mut self, after: Duration, news: News) {
        self.coming.push((self.now + after, news));
    }

    /// The next news up to this time, the earliest first and otherwise in the order in which it was sent.
    fn next(&mut self, until: Instant) -> Option<(Instant, News)> {
        let first = self.coming.iter().map(|(at, _)| *at).min().filter(|at| *at <= until)?;
        let which = self.coming.iter().position(|(at, _)| *at == first)?;
        Some(self.coming.remove(which))
    }

    pub fn told_texts(&self) -> Vec<&str> {
        self.told.iter().map(|(text, _)| text.as_str()).collect()
    }
}

#[derive(Clone)]
struct Fake(Rc<RefCell<Outside>>);

impl Ears for Fake {
    fn open(&mut self) {
        let mut outside = self.0.borrow_mut();
        outside.ears_opened += 1;
        outside.ears_open = true;
        if let Some(reason) = outside.ears_refusal.clone() {
            outside.ears_open = false;
            outside.soon(ms(5), News::Heard(Heard::Failed(reason)));
        }
    }
    fn close(&mut self) {
        self.0.borrow_mut().ears_open = false;
    }
    fn learn(&mut self, sentence: &str, was_for_eyeline: bool) {
        self.0.borrow_mut().learned.push(format!("{sentence} {was_for_eyeline}"));
    }
    fn knows_owner(&self) -> bool {
        self.0.borrow().knows_owner
    }
    fn set_hears_anybody(&mut self, on: bool) {
        self.0.borrow_mut().hears_anybody = on;
    }
}

impl Voice for Fake {
    fn say(&mut self, sentence: &str) {
        self.0.borrow_mut().said.push(sentence.into());
    }
    fn hush(&mut self) {
        let mut outside = self.0.borrow_mut();
        outside.hushes += 1;
        outside.is_paused = false;
    }
    fn pause(&mut self) {
        let mut outside = self.0.borrow_mut();
        outside.pauses += 1;
        outside.is_paused = true;
    }
    fn resume(&mut self) {
        self.0.borrow_mut().is_paused = false;
    }
}

struct FakeMind(Fake);

impl Drop for FakeMind {
    fn drop(&mut self) {
        self.0.0.borrow_mut().mind_runs = false;
    }
}

impl Mind for FakeMind {
    fn order(&mut self, order: Order) {
        let mut outside = self.0.0.borrow_mut();
        let takes = outside.mind_takes;
        match order {
            Order::Start => {
                outside.starts += 1;
                outside.mind_runs = true;
                if let Some(reason) = outside.mind_refusal.clone() {
                    outside.soon(takes, News::Thought(Thought::Failed(reason)));
                }
            }
            Order::Tell { text, picture } => {
                outside.told.push((text, picture));
                outside.order.push("told".into());
            }
            Order::Answer { id, allow } => outside.answers.push(format!("{id} {allow}")),
            Order::StopTask(id) => outside.stopped.push(id),
            Order::Interrupt => {
                outside.interrupts += 1;
                outside.is_holding = false;
                outside.soon(takes, News::Thought(Thought::Done));
            }
            Order::Forget => outside.forgets += 1,
            Order::Hold => {
                outside.is_holding = outside.can_hold;
                let holds = outside.can_hold;
                outside.soon(takes, News::Thought(Thought::Holds(holds)));
            }
            Order::Wait => outside.hands_wait.push(true),
            Order::Harmless(on) => outside.lets_harmless.push(on),
            Order::Release => {
                if outside.hands_wait.last() == Some(&true) {
                    outside.hands_wait.push(false);
                }
                outside.is_holding = false;
                outside.releases += 1;
            }
            Order::WorksAlone(on) => outside.mind_works_alone = on,
            Order::SavesUsage(saves) => outside.saves = saves,
            Order::SignIn => outside.pages += 1,
            Order::CancelSignIn => outside.pages_closed += 1,
        }
    }
}

impl Screen for Fake {
    fn warm(&mut self) {
        self.0.borrow_mut().warmed += 1;
    }
    fn look(&mut self) {
        let mut outside = self.0.borrow_mut();
        let view = outside.views.pop_front().unwrap_or(Sight::Same);
        let takes = std::mem::take(&mut outside.look_takes);
        outside.soon(takes, News::Seen(view));
    }
    fn forget(&mut self) {
        self.0.borrow_mut().forgotten += 1;
    }
}

impl Hands for Fake {
    fn apps(&mut self) -> Arc<Vec<String>> {
        self.0.borrow().apps.clone()
    }
    fn front(&mut self) -> Option<String> {
        self.0.borrow().front.clone()
    }
    fn stay_ready(&mut self, on: bool) {
        self.0.borrow_mut().stays_ready = on;
    }
    fn get_ready(&mut self) {
        self.0.borrow_mut().times_ready += 1;
    }
    fn look(&mut self, id: u64) {
        let mut outside = self.0.borrow_mut();
        outside.looks += 1;
        let (things, takes) = (outside.things.clone(), outside.things_take);
        outside.soon(takes, News::Things { id, things });
    }
    fn look_in(&mut self, id: u64, app: &str) {
        let mut outside = self.0.borrow_mut();
        outside.looked_in.push(app.into());
        let things = outside.elsewhere.iter().find(|things| things.app == app).cloned();
        let takes = outside.things_take;
        outside.soon(takes, News::Things { id, things });
    }
    fn folders(&mut self, _: &str) {
        let mut outside = self.0.borrow_mut();
        let folders = outside.folders.clone();
        outside.soon(Duration::ZERO, News::Folders(folders));
    }
    fn act(&mut self, id: u64, deed: &Deed, app: Option<&str>) {
        let mut outside = self.0.borrow_mut();
        outside.did.push(deed.clone());
        outside.order.push("act".into());
        if matches!(deed, Deed::Type(_)) && outside.things_once_typed.is_some() {
            outside.things = outside.things_once_typed.clone();
        }
        outside.did_in.push(app.map(String::from));
        let (outcome, takes) = (outside.outcome.clone(), outside.act_takes);
        outside.soon(takes, News::Acted { id, outcome });
    }
    fn handled(&mut self, id: u64, within: Duration) {
        let mut outside = self.0.borrow_mut();
        outside.used_within = Some(within);
        let (done, takes) = (outside.used.clone(), outside.using_takes);
        outside.soon(takes, News::Handled { id, done });
    }
    fn order(&mut self, id: u64, text: &str, front: Option<&str>, is_over: bool) {
        let mut outside = self.0.borrow_mut();
        outside.about_orders.push(format!("{}: {text}", if is_over { "over" } else { "order" }));
        outside.asked_in.push(front.map(String::from));
        let (known, takes) = ((outside.knows)(text, is_over), outside.knowing_takes);
        outside.soon(takes, News::Known { id, known });
    }
    fn clear_step(&mut self, id: u64, text: &str, _: Option<&str>) {
        let mut outside = self.0.borrow_mut();
        outside.about_orders.push(format!("clear: {text}"));
        let (known, takes) = ((outside.clear)(text), outside.knowing_takes);
        outside.soon(takes, News::Known { id, known });
    }
    fn learn(&mut self, text: &str, reply: &str) {
        self.0.borrow_mut().about_orders.push(format!("learn: {text} / {reply}"));
    }
    fn wrong(&mut self, all: bool) {
        self.0.borrow_mut().about_orders.push(if all { "wrong all" } else { "wrong" }.into());
    }
    fn has_learnt(&self) -> bool {
        self.0.borrow().has_learnt
    }
    fn leave(&mut self, id: u64) {
        self.0.borrow_mut().left.push(id);
    }
    fn halt(&mut self, what: Halt) {
        self.0.borrow_mut().order.push(match what {
            Halt::Talk => "halt talk".into(),
            Halt::Everything => "halt everything".into(),
            Halt::Task(id) => format!("halt {id}"),
        });
    }
    fn lift(&mut self, id: u64) {
        self.lifts(id, "lift");
    }
    fn break_off(&mut self, id: u64) {
        self.lifts(id, "break off");
    }
    fn they_speak(&mut self) {
        let mut outside = self.0.borrow_mut();
        let now = outside.now;
        outside.speaks.push(now);
    }
}

impl Fake {
    fn lifts(&self, id: u64, what: &str) {
        let mut outside = self.0.borrow_mut();
        outside.order.push(what.into());
        let (takes, done) = (outside.lift_takes, outside.lifts);
        outside.soon(takes, News::Lifted { id, done });
    }
}

pub struct Bar {
    outside: Rc<RefCell<Outside>>,
    pub talk: Conversation,
}

impl Bar {
    pub fn new() -> Bar {
        Bar::on(System::Mac)
    }

    pub fn on(system: System) -> Bar {
        Bar::made(system, None)
    }

    /// It keeps its habits in this file.
    pub fn made(system: System, habits: Option<PathBuf>) -> Bar {
        let fake = Fake(Rc::new(RefCell::new(Outside::new())));
        let parts = Parts {
            ears: Box::new(fake.clone()),
            voice: Box::new(fake.clone()),
            mind: Box::new(FakeMind(fake.clone())),
            screen: Box::new(fake.clone()),
            hands: Some(Box::new(fake.clone())),
            habits,
            usage: None,
        };
        let mut bar = Bar { talk: Conversation::on(system, parts, "Claude"), outside: fake.0 };
        bar.tell(News::Begin);
        bar.rest();
        bar.think([Thought::Ready]);
        bar
    }

    /// Looks at what the parts were asked.
    pub fn outside(&self) -> Ref<'_, Outside> {
        self.outside.borrow()
    }

    /// Changes how they answer.
    pub fn set(&mut self) -> RefMut<'_, Outside> {
        self.outside.borrow_mut()
    }

    pub fn tell(&mut self, news: News) {
        let now = self.outside.borrow().now;
        self.talk.handle(news, now);
    }

    /// Time passes. What comes in the meantime comes, and the conversation is woken when it asked for it.
    pub fn pass(&mut self, time: Duration) {
        let until = self.outside.borrow().now + time;
        loop {
            let wake = self.talk.next_wake().filter(|wake| *wake <= until);
            let coming = self.outside.borrow_mut().next(wake.unwrap_or(until));
            let (at, news) = match (coming, wake) {
                (Some(coming), _) => coming,
                (None, Some(wake)) => (wake, News::Clock),
                (None, None) => break,
            };
            let now = self.outside.borrow().now.max(at);
            self.outside.borrow_mut().now = now;
            self.talk.handle(news, now);
            // It would never sleep again.
            assert!(self.talk.next_wake().is_none_or(|wake| wake > now), "asks to be woken for what is over");
        }
        self.outside.borrow_mut().now = until;
    }

    pub fn rest(&mut self) {
        self.pass(ms(20));
    }

    pub fn look_at_the_question(&mut self) {
        self.pass(ms(750));
    }

    pub fn hear<const N: usize>(&mut self, all: [Heard; N]) {
        all.into_iter().for_each(|heard| self.tell(News::Heard(heard)));
        self.rest();
    }

    /// These are the first and the last words that are heard of a sentence.
    pub fn hear_said(&mut self, words: &str, said: &str) {
        self.hear([Heard::Words(words.into()), Heard::Said(said.into())]);
    }

    pub fn words(&mut self, words: &str) {
        self.hear([Heard::Words(words.into())]);
    }

    pub fn said(&mut self, said: &str) {
        self.hear([Heard::Said(said.into())]);
    }

    /// The words, a breath and a pause after them, all known.
    pub fn pause(&mut self, after: &str) {
        self.hear([Heard::Words(after.into()), Heard::Breath(after.into()), Heard::Pause(after.into())]);
    }

    pub fn think<const N: usize>(&mut self, thoughts: [Thought; N]) {
        thoughts.into_iter().for_each(|thought| self.tell(News::Thought(thought)));
    }

    pub fn answer(&mut self, id: &str, allow: bool) {
        self.tell(News::Answer { id: id.into(), allow });
    }

    /// The program throws the conversation away. Whether the AI still runs then.
    pub fn end(self) -> bool {
        drop(self.talk);
        self.outside.borrow().mind_runs
    }

    pub fn question(&self) -> Option<&str> {
        self.talk.state().question.as_ref().map(|question| question.id.as_str())
    }
}

/// So many tasks go on: "task-1" and so on.
pub fn background(count: usize) -> Thought {
    Thought::Background((1..=count).map(|n| Task { id: format!("task-{n}"), name: format!("Task {n}") }).collect())
}

pub fn saying(piece: &str) -> Thought {
    Thought::Saying(piece.into())
}

pub fn asks(id: &str, what: &str) -> Thought {
    Thought::Asks { id: id.into(), what: what.into() }
}

pub fn thing(id: u64, role: &str, label: &str) -> Thing {
    let (role, label) = (role.into(), label.into());
    Thing { id, role, label, w: 9.0, h: 9.0, enabled: true, ..Thing::default() }
}

/// These can be used in the app in front.
pub fn in_front<const N: usize>(elements: [Thing; N]) -> Option<Things> {
    Some(Things { app: text("Chat"), elements: elements.into(), ..Things::default() })
}

pub fn open_app(name: &str) -> Deed {
    Deed::OpenApp(name.into())
}

pub fn key(key: &str, held: &[&str]) -> Deed {
    Deed::Key { key: key.into(), held: held.iter().map(|key| key.to_string()).collect() }
}

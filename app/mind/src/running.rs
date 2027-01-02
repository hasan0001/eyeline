use crate::child::Life;
use parts::{Mind, Order, Window};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// So long a program may take until it says that it has heard something, whatever it is at. After that it hangs, and is ended.
pub(crate) const HEARS_WITHIN: Duration = Duration::from_secs(10);
/// And so long until it has started. Some look for updates first, or start a server.
pub(crate) const STARTS_WITHIN: Duration = Duration::from_secs(60);

/// What an adapter hears, one after the other: the orders, and what the AI's program says.
pub(crate) enum Event {
    Order(Order),
    Said(Life, Value),
    /// The AI's program has ended by itself.
    Ended(Life),
    /// What Eyeline watched for the AI is ready: its id, and what there is to say.
    Ready(String, String),
    /// The page where the person signs in is over, and whether they have.
    SignedIn(bool),
    /// The same when they have not, and the AI's program has said why.
    TurnedAway(String),
    /// The list of models that `codex debug models` writes, made ready, if there is one.
    Listed(Option<PathBuf>),
    /// How full the person's plan is, from a program that is asked for it. None when it did not say.
    Plan(Option<Vec<Window>>),
    /// What Eyeline's own connector says, which does the steps that the AI writes as lines. None: it has ended.
    Acted(Option<Value>),
    /// Nobody needs the mind any more.
    Over,
}

/// The conversation with one AI's program.
pub(crate) trait Adapter {
    fn order(&mut self, order: Order);
    fn hear(&mut self, said: Value);
    /// The program has ended by itself.
    fn ended(&mut self);
    fn ready(&mut self, _id: &str, _said: &str) {}
    fn signed_in(&mut self, _is_in: bool) {}
    fn turned_away(&mut self, _why: &str) {}
    fn listed(&mut self, _models: Option<PathBuf>) {}
    fn planned(&mut self, _plan: Option<Vec<Window>>) {}
    fn acted(&mut self, _said: Option<Value>) {}
    /// How long it waits for an answer of the program. When that time comes, `late` is called.
    fn limit(&self) -> Option<Instant> {
        None
    }
    fn late(&mut self) {}
    /// When it has time for something that nobody waits for. Then `quiet` is called.
    fn rests(&self) -> Option<Instant> {
        None
    }
    fn quiet(&mut self) {}
}

/// An adapter on a thread of its own. When this is dropped, the AI's program ends.
pub(crate) struct Running {
    queue: Sender<Event>,
    thread: Option<JoinHandle<()>>,
}

impl Running {
    pub fn start<A: Adapter>(adapter: impl FnOnce(Sender<Event>) -> A + Send + 'static) -> Running {
        let (queue, events) = mpsc::channel();
        let mine = queue.clone();
        let thread = thread::spawn(move || {
            let mut adapter = adapter(mine);
            loop {
                let event = match adapter.limit().into_iter().chain(adapter.rests()).min() {
                    None => events.recv().map_err(|_| RecvTimeoutError::Disconnected),
                    Some(limit) => events.recv_timeout(limit.saturating_duration_since(Instant::now())),
                };
                match event {
                    Ok(Event::Order(order)) => adapter.order(order),
                    Ok(Event::Said(life, said)) if life.goes_on() => adapter.hear(said),
                    Ok(Event::Ended(life)) if life.goes_on() => adapter.ended(),
                    Ok(Event::Ready(id, said)) => adapter.ready(&id, &said),
                    Ok(Event::SignedIn(is_in)) => adapter.signed_in(is_in),
                    Ok(Event::TurnedAway(why)) => adapter.turned_away(&why),
                    Ok(Event::Listed(models)) => adapter.listed(models),
                    Ok(Event::Plan(plan)) => adapter.planned(plan),
                    Ok(Event::Acted(said)) => adapter.acted(said),
                    Ok(Event::Said(..) | Event::Ended(_)) => {}
                    Err(RecvTimeoutError::Timeout) if adapter.limit().is_some_and(|limit| limit <= Instant::now()) => {
                        adapter.late();
                    }
                    Err(RecvTimeoutError::Timeout) => adapter.quiet(),
                    Ok(Event::Over) | Err(RecvTimeoutError::Disconnected) => break,
                }
            }
        });
        Running { queue, thread: Some(thread) }
    }
}

impl Mind for Running {
    fn order(&mut self, order: Order) {
        let _ = self.queue.send(Event::Order(order));
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.queue.send(Event::Over);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

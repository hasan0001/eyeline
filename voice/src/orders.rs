use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::Duration;

/// What is to be said. "hush" empties it and stops what is being said.
#[derive(Default)]
pub struct Orders {
    waiting: Mutex<VecDeque<Order>>,
    arrived: Condvar,
    /// Grows with every hush.
    turn: AtomicUsize,
    /// Nobody will order anything any more.
    is_closed: AtomicBool,
}

#[derive(Debug, PartialEq)]
pub struct Order {
    pub number: u32,
    pub text: String,
}

/// So many letters are said in one go: as many as the voice takes at once.
const TOGETHER: usize = 220;

impl Orders {
    pub fn add(&self, line: &str) {
        let mut waiting = self.waiting.lock().unwrap();
        if line == "hush" {
            self.turn.fetch_add(1, Ordering::SeqCst);
            waiting.clear();
            return;
        }
        let Some((number, text)) = line.strip_prefix("say ").and_then(|rest| rest.split_once(' ')) else { return };
        let Ok(number) = number.parse() else { return };
        waiting.push_back(Order { number, text: text.to_owned() });
        self.arrived.notify_one();
    }

    pub fn is_current(&self, turn: usize) -> bool {
        self.turn.load(Ordering::SeqCst) == turn
    }

    /// Waits until there is something to say. False when there never will be.
    pub fn wait(&self) -> bool {
        let is_idle = |waiting: &mut VecDeque<Order>| waiting.is_empty() && !self.is_closed.load(Ordering::SeqCst);
        !self.arrived.wait_while(self.waiting.lock().unwrap(), is_idle).unwrap().is_empty()
    }

    /// Forgets what waits, stops what is being said, and lets nobody wait any more.
    pub fn close(&self) {
        self.is_closed.store(true, Ordering::SeqCst);
        self.add("hush");
        self.arrived.notify_all();
    }

    /// Waits for the next order, and takes those that wait behind it. They belong to the turn that comes with them.
    /// Nothing, when none has come for so long.
    pub fn next(&self, patience: Duration) -> Option<(Vec<Order>, usize)> {
        let waiting = self.waiting.lock().unwrap();
        let is_idle = |waiting: &mut VecDeque<Order>| waiting.is_empty() && !self.is_closed.load(Ordering::SeqCst);
        let (mut waiting, _) = self.arrived.wait_timeout_while(waiting, patience, is_idle).unwrap();
        let mut group = vec![waiting.pop_front()?];
        let mut length = group[0].text.len();
        while let Some(next) = waiting.front().filter(|next| length + next.text.len() <= TOGETHER) {
            length += next.text.len();
            group.extend(waiting.pop_front());
        }
        Some((group, self.turn.load(Ordering::SeqCst)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn next(orders: &Orders) -> (Vec<Order>, usize) {
        orders.next(Duration::ZERO).unwrap()
    }

    fn numbers(orders: &Orders) -> Vec<u32> {
        next(orders).0.iter().map(|order| order.number).collect()
    }

    #[test]
    fn what_waits_together_is_said_together() {
        let orders = Orders::default();
        orders.add("say 1 Done.");
        orders.add("say 2 The folder is open.");
        orders.add(&format!("say 3 {}", "long ".repeat(50)));
        assert_eq!(numbers(&orders), [1, 2]);
        assert_eq!(numbers(&orders), [3]);
    }

    #[test]
    fn a_hush_empties_it_and_ends_the_turn() {
        let orders = Orders::default();
        orders.add("say 1 Done.");
        let (_, turn) = next(&orders);
        assert!(orders.is_current(turn));
        orders.add("say 2 Next.");
        orders.add("hush");
        orders.add("say 3 New.");
        assert!(!orders.is_current(turn));
        let (group, turn) = next(&orders);
        assert_eq!(group, [Order { number: 3, text: "New.".into() }]);
        assert!(orders.is_current(turn));
    }

    #[test]
    fn nobody_waits_for_orders_that_never_come() {
        let orders = Orders::default();
        orders.add("say 1 Done.");
        assert!(orders.wait());
        std::thread::scope(|scope| {
            next(&orders);
            let waiting = scope.spawn(|| orders.wait());
            orders.close();
            assert!(!waiting.join().unwrap());
        });
        assert_eq!(orders.next(Duration::from_secs(60)), None);
    }

    #[test]
    fn what_is_no_order_is_ignored() {
        let orders = Orders::default();
        ["", "say", "say x Hello", "sing 4 Hello", "say 5"].iter().for_each(|line| orders.add(line));
        orders.add("say 6 Hello.");
        assert_eq!(numbers(&orders), [6]);
        assert_eq!(orders.next(Duration::from_millis(5)), None);
    }
}

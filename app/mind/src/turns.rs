use std::collections::HashSet;

/// Which of the messages to Claude Code are still being answered. After an interruption, what is left of the old answer
/// can come later than the next message goes out, and must not be taken for the answer to that one.
#[derive(Default)]
pub(crate) struct Turns {
    /// Claude Code says something, asked or not.
    pub is_running: bool,
    open: HashSet<String>,
    /// Interrupted, and not yet over.
    stale: HashSet<String>,
    /// An answer of its own accord was interrupted.
    is_own_stale: bool,
    /// It says when it begins and ends with a message. Versions that do not cannot be asked early.
    is_clear: bool,
}

impl Turns {
    /// What comes now is not for the person.
    pub fn is_stale(&self) -> bool {
        !self.stale.is_empty() || self.is_own_stale
    }

    /// Nothing that an interruption could hit.
    pub fn are_over(&self) -> bool {
        self.is_clear && !self.are_there()
    }

    /// It is answering something, or is about to.
    pub fn are_there(&self) -> bool {
        self.is_running || !self.open.is_empty() || self.is_stale()
    }

    /// Nobody has said anything, and what it answers was ready in the background.
    pub fn are_its_own(&self) -> bool {
        self.open.is_empty()
    }

    /// It says that it has got a message, as soon as it has.
    pub fn are_told(&self) -> bool {
        self.is_clear
    }

    pub fn tell(&mut self, message: &str) {
        self.open.insert(message.into());
    }

    /// A task in the background has ended. What came of it is told next.
    pub fn expect_more(&mut self) {
        if self.is_clear {
            self.is_running = true;
        }
    }

    pub fn interrupt(&mut self) {
        if self.is_clear {
            self.is_own_stale = self.is_running && self.open.is_empty() && self.stale.is_empty();
            self.stale.extend(self.open.drain());
        } else {
            self.open.clear();
        }
    }

    /// Whatever is still said of these answers is for nobody: the next message has taken their place.
    pub fn let_go(&mut self) {
        self.interrupt();
    }

    /// `state`: "queued", "started", "completed" or "cancelled".
    pub fn follow(&mut self, message: &str, state: &str) {
        self.is_clear = true;
        match state {
            "completed" | "cancelled" => {
                self.open.remove(message);
                self.stale.remove(message);
            }
            "started" if self.open.contains(message) => {
                // It takes one after the other, so those before are over.
                self.stale.clear();
                self.is_own_stale = false;
            }
            _ => {}
        }
    }

    /// An answer has ended. True when it was an interrupted one.
    pub fn end(&mut self) -> bool {
        let was_stale = self.is_stale();
        self.is_running = false;
        self.is_own_stale = false;
        if !self.is_clear {
            self.open.clear();
        }
        was_stale
    }
}

//! Finds simple commands at the beginning of what somebody says, while they say it. It is certain or it leaves the words to
//! the AI: nothing here guesses.

pub(crate) mod words;

use crate::apps::{Apps, Match};
use crate::hands::{Deed, Folder, Thing, Things};
use crate::likeness::{is_near, is_same, plain, sounds_same};
use crate::risky::{is_risky, may_be_ordered, sends};
use crate::system::System;
use std::collections::HashMap;
use words::{Shortcut, Word, starts};

pub use words::{begins_order, wants_hands};

/// Something simple that needs no AI.
#[derive(Clone, Debug, PartialEq)]
pub struct Reflex {
    pub deed: Deed,
    /// "Opening Notes", for the eye to show.
    pub doing: String,
    /// "opened Notes", for the AI.
    pub done: String,
    /// It is repeated until the person says something.
    pub goes_on: bool,
    /// Said aloud, when the person could not know which one it took.
    pub says: Option<String>,
}

/// How far the sentence has come.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Moment {
    #[default]
    Speaking,
    Breath,
    Pause,
    Over,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub reflex: Reflex,
    /// How many words of the sentence it ends after.
    pub end: usize,
}

/// What becomes of the words after the last step.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Rest {
    /// Every word has been used.
    #[default]
    Nothing,
    /// It can still become a command.
    More,
    NeedsThings,
    NeedsFolder(String),
    /// The engine is asked whether it knows these words.
    NeedsEngine,
    Ai,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reading {
    pub steps: Vec<Step>,
    pub rest: Rest,
}

pub struct Reflexes {
    pub system: System,
    pub apps: Apps,
    /// The folders found for a name, when somebody has searched.
    pub folders: HashMap<String, Vec<Folder>>,
    /// How far it scrolled last, for "keep going".
    pub last_scroll: i32,
    /// Something was done a moment ago, by the eye or by the AI. "Undo that" can mean that, and only the AI knows how.
    pub has_acted: bool,
    /// What their eyes rest on, when a camera follows them.
    pub looked_at: Option<Thing>,
    /// What can be clicked, each with its plain name, when somebody has looked.
    things: Option<Vec<Seen>>,
}

struct Seen {
    thing: Thing,
    said: Vec<String>,
}

/// One command, or why there is none.
enum Found {
    /// Ends before the word `end`. When nothing follows, it can run from the moment `from` on.
    One {
        reflex: Reflex,
        end: usize,
        from: Moment,
    },
    Not(Rest),
}

impl Found {
    const AI: Found = Found::Not(Rest::Ai);
    const MORE: Found = Found::Not(Rest::More);
    const NEEDS_THINGS: Found = Found::Not(Rest::NeedsThings);
}

impl Reflexes {
    pub fn new(system: System, apps: Apps) -> Reflexes {
        let folders = HashMap::new();
        Reflexes { system, apps, folders, last_scroll: 0, has_acted: false, looked_at: None, things: None }
    }

    pub fn see(&mut self, things: Option<Things>) {
        let seen = |thing: Thing| Seen { said: plain(&thing.label), thing };
        self.things = things.map(|things| things.elements.into_iter().map(seen).collect());
    }

    /// It begins with "and" or "then".
    pub fn goes_on(text: &str) -> bool {
        words::split(text).first().is_some_and(Word::is_link)
    }

    /// `start`: the words before it have been dealt with, and `last` was the last thing done for them.
    pub fn read(&self, text: &str, moment: Moment, start: usize, last: Option<&Deed>) -> Reading {
        let words = words::split(text);
        let (mut reading, mut at) = (Reading::default(), start);
        while start > 0 && at < words.len() && words::TAILS.contains(&words[at].plain.as_str()) {
            at += 1;
        }
        loop {
            at = words::skip_lead_in(&words, at);
            if at >= words.len() {
                if start == 0 && reading.steps.is_empty() {
                    reading.rest = Rest::Ai;
                } else if moment < Moment::Over && words.last().is_some_and(Word::is_link) {
                    reading.rest = Rest::More;
                }
                return reading;
            }
            let mut found = self.command(&words, at, moment);
            // "Open Notes and Mail." But "and mail it to Tom" is not over yet.
            let before = reading.steps.last().map(|step| &step.reflex.deed).or(last);
            if matches!((&found, before), (Found::Not(Rest::Ai), Some(Deed::OpenApp(_))))
                && let Found::One { reflex, end, .. } = self.app(&words, at, moment, true)
            {
                found = Found::One { reflex, end, from: Moment::Over };
            }
            let (reflex, mut end, from) = match found {
                Found::Not(rest) => {
                    reading.rest = if rest == Rest::More && moment == Moment::Over { Rest::Ai } else { rest };
                    return reading;
                }
                Found::One { reflex, end, from } => (reflex, end, from),
            };
            while end < words.len() && words::TAILS.contains(&words[end].plain.as_str()) && !words[end - 1].ends {
                end += 1;
            }
            if end == words.len() {
                if moment < from {
                    reading.rest = Rest::More;
                    return reading;
                }
            } else if !is_settled(&words, end, moment, from) {
                // One more word may show where it ends, but not after "Scroll down to".
                let can_wait = words[end].is_link() && end + 2 >= words.len();
                reading.rest = if can_wait && moment < Moment::Over { Rest::More } else { Rest::Ai };
                return reading;
            }
            reading.steps.push(Step { reflex, end });
            at = end;
        }
    }

    fn command(&self, words: &[Word], at: usize, moment: Moment) -> Found {
        let said: Vec<&str> = words[at..].iter().map(|word| word.plain.as_str()).collect();
        if let Some(shortcut) = self.shortcut(&said) {
            let (key, held) = self.system.keys(shortcut.command);
            let deed = Deed::Key { key: key.into(), held: held.iter().map(|key| key.to_string()).collect() };
            let reflex = Reflex::new(deed, shortcut.doing, shortcut.done);
            return Found::One { reflex, end: at + shortcut.phrase.len(), from: shortcut.from };
        }
        let begins = |phrase: &[&str]| phrase.len() > said.len() && starts(phrase, &said);
        if moment < Moment::Over
            && words::SHORTCUTS.iter().any(|shortcut| begins(&shortcut.phrase))
            // "Next", "zoom": what it is comes with the next word.
            && !["go", "switch", "open", "select"].contains(&said[0])
        {
            return Found::MORE;
        }
        match said[0] {
            "scroll" | "keep" | "page" => return self.scroll(&said, at),
            "type" => return self.type_text(words, at, moment),
            "send" => return self.send(&said, at),
            verb if verb.starts_with("click") || words::PRESSES.contains(&verb) => return self.click(words, at),
            _ => {}
        }
        if starts(&said, &["go", "to", "the", "top"]) || starts(&said, &["go", "to", "the", "bottom"]) {
            return self.scroll(&said, at);
        }
        let Some(verb) = words::OPENS.iter().find(|verb| starts(&said, verb)) else {
            return if words::OPENS.iter().any(|verb| begins(verb)) { Found::MORE } else { Found::AI };
        };
        if said.len() == verb.len() {
            return Found::MORE;
        }
        self.open(words, at + verb.len(), moment, verb[0])
    }

    fn scroll(&self, said: &[&str], at: usize) -> Found {
        let mut rest = Rested { said, next: 1 };
        let step = |mut rest: Rested, amount: i32, doing: String, done: String, goes_on: bool| {
            let _ =
                rest.has("the page") || rest.has("on the page") || rest.has("of the page") || rest.has("of this page");
            let reflex = Reflex { goes_on, ..Reflex::new(Deed::Scroll(amount), &doing, &done) };
            Found::One { reflex, end: at + rest.next, from: Moment::Breath }
        };
        if said[0] == "keep" {
            if said.len() == 1 {
                return Found::MORE;
            }
            if !rest.has("scrolling") && !(rest.has("going") && self.last_scroll != 0) {
                return Found::AI;
            }
            let down = rest.has("down") || (!rest.has("up") && self.last_scroll >= 0);
            let way = if down { "down" } else { "up" };
            let amount = if down { 5 } else { -5 };
            return step(rest, amount, format!("Scrolling {way}"), format!("kept scrolling {way}"), true);
        }
        if said[0] != "go" {
            let _ = rest.has("back") || rest.has("all the way");
        }
        if rest.next >= said.len() {
            return Found::MORE;
        }
        let down = rest.has("down") || rest.has("town");
        let up = !down && rest.has("up");
        rest.has("all the way");
        for (place, amount) in [("top", -1000), ("bottom", 1000), ("beginning", -1000), ("end", 1000)] {
            if rest.has(&format!("to the {place}")) || rest.has(&format!("to the very {place}")) {
                return step(rest, amount, format!("Going to the {place}"), format!("scrolled to the {place}"), false);
            }
        }
        if !down && !up {
            let can_be_a_place = said.len() < 5 && "to the top".starts_with(&said[rest.next..].join(" "));
            return if can_be_a_place { Found::MORE } else { Found::AI };
        }
        let mut amount = 10;
        if ["a little bit", "a little", "a bit", "a tiny bit", "slightly"].iter().any(|little| rest.has(little)) {
            amount = 3;
        }
        if rest.has("a lot") {
            amount = 30;
        }
        let _ = rest.has("more") || rest.has("some more") || rest.has("further") || rest.has("again");
        let (way, amount) = if down { ("down", amount) } else { ("up", -amount) };
        step(rest, amount, format!("Scrolling {way}"), format!("scrolled {way}"), false)
    }

    fn open(&self, words: &[Word], at: usize, moment: Moment, verb: &str) -> Found {
        // The name ends where something new begins.
        let said: Vec<&str> = words[at..].iter().map(|word| word.plain.as_str()).collect();
        let clause: Vec<&str> = said.iter().copied().take_while(|word| !words::LINKS.contains(word)).collect();
        if let Some(end) = clause.iter().position(|word| ["folder", "directory"].contains(word)) {
            let name = without_articles(&clause[..end]);
            if !name.is_empty() {
                return self.folder(&name.join(" "), at + end + 1);
            }
            return match clause.get(end + 1) {
                None => Found::MORE,
                Some(&("called" | "named")) => self.folder(&clause[end + 2..].join(" "), at + clause.len()),
                Some(_) => Found::AI,
            };
        }
        let has_article = words::ARTICLES.contains(&said[0]);
        let name = without_articles(&clause);
        if let [only @ ("downloads" | "desktop" | "documents")] = name
            && (clause.len() == 1 || said[0] == "my")
        {
            return self.folder(only, at + clause.len());
        }
        // "Tab" is often written as "time". Which tab it is has to be right anyway.
        if let Some(end) = clause.iter().position(|word| ["tab", "tap", "time"].contains(word))
            && end > 0
            && (clause[end] == "tab" || end == clause.len() - 1)
        {
            return self.tab(without_articles(&clause[..end]), at + end + 1);
        }
        let found = self.app(words, at, moment, !has_article);
        if let Found::One { reflex, .. } = &found
            && ["go", "jump", "take"].contains(&verb)
        {
            // "Go to messages" can be a place in the app in front.
            let Some(things) = &self.things else { return Found::NEEDS_THINGS };
            if let Deed::OpenApp(app) = &reflex.deed {
                let app = plain(app);
                if things.iter().any(|seen| seen.said == app) {
                    return Found::AI;
                }
            }
        }
        if !matches!(found, Found::Not(Rest::Ai)) || has_article || !(1..=3).contains(&clause.len()) {
            return found;
        }
        if moment == Moment::Speaking {
            return Found::MORE;
        }
        let Some(things) = &self.things else { return Found::NEEDS_THINGS };
        // "Open the second mail" is for the AI. A tab, a link or a button with just this name is not.
        let roles: &[&str] = if verb == "open" { &["tab", "link", "button", "menu", "menuitem"] } else { &["tab"] };
        thing(name, things, Some(roles), at + clause.len(), true, false)
    }

    fn app(&self, words: &[Word], at: usize, moment: Moment, is_bare: bool) -> Found {
        let articles = words[at..].iter().take_while(|word| words::ARTICLES.contains(&word.plain.as_str())).count();
        let start = at + articles;
        if start >= words.len() {
            return Found::MORE;
        }
        let said: Vec<&str> = words[start..].iter().map(|word| word.plain.as_str()).collect();
        let more = if moment < Moment::Over { Found::MORE } else { Found::AI };
        match self.apps.find(&said) {
            Match::None => Found::AI,
            Match::Begins => more,
            Match::App { name, words: count, goes_on } => {
                let mut end = start + count;
                let is_called_app = matches!(said.get(count), Some(&("app" | "application")));
                // "Open the calendar" can be one on the screen.
                if !is_bare && !is_called_app {
                    return if end == words.len() { more } else { Found::AI };
                }
                if is_called_app {
                    end += 1;
                }
                let (doing, done) = (format!("Opening {name}"), format!("opened the app {name}"));
                let from = if goes_on && !is_called_app { Moment::Over } else { Moment::Breath };
                Found::One { reflex: Reflex::new(Deed::OpenApp(name), &doing, &done), end, from }
            }
        }
    }

    fn folder(&self, name: &str, end: usize) -> Found {
        if name.is_empty() {
            return Found::MORE;
        }
        let Some(found) = self.folders.get(name) else { return Found::Not(Rest::NeedsFolder(name.into())) };
        let Some(first) = found.first() else { return Found::AI };
        let (said, its) = (plain(name), plain(first.name()));
        // Several that only contain the name: somebody has to choose.
        if !is_same(&said, &its) && !sounds_same(&said, &its) && found.len() > 1 {
            return Found::AI;
        }
        let (doing, done) = (format!("Opening {}", first.name()), format!("opened the folder {}", first.path));
        let says = format!("I opened the {} folder in {}.", first.name(), first.above());
        let reflex = Reflex {
            says: (found.len() > 1).then_some(says),
            ..Reflex::new(Deed::OpenFolder(first.path.clone()), &doing, &done)
        };
        Found::One { reflex, end, from: Moment::Breath }
    }

    fn tab(&self, name: &[&str], end: usize) -> Found {
        if name.is_empty() || name.iter().any(|word| words::VAGUE.contains(word)) {
            return Found::AI;
        }
        let Some(things) = &self.things else { return Found::NEEDS_THINGS };
        let tabs = |fits: &dyn Fn(&[String]) -> bool| -> Vec<&Thing> {
            let tabs = things.iter().filter(|seen| seen.thing.role == "tab" && seen.thing.enabled);
            tabs.filter(|seen| fits(&seen.said)).map(|seen| &seen.thing).collect()
        };
        let exact = || tabs(&|label| is_same(name, label));
        let sounds = || tabs(&|label| sounds_same(name, label));
        // The title of a page says more than anybody does: "Message Board | Dashboard".
        let partly = || tabs(&|label| name.iter().all(|word| label.iter().any(|its| its == word)));
        let mut these = exact();
        if these.is_empty() {
            these = sounds();
        }
        if these.is_empty() {
            these = partly();
        }
        match these[..] {
            [only] => Found::One { reflex: Reflex::click(only), end, from: Moment::Breath },
            _ => Found::AI,
        }
    }

    fn click(&self, words: &[Word], at: usize) -> Found {
        let mut said: Vec<&str> = words[at..].iter().map(|word| word.plain.as_str()).collect();
        let mut start = at + 1;
        match said[0].strip_prefix("click") {
            Some("ed" | "s" | "ing" | "er") => return Found::AI,
            // Heard as one word: "ClickInbox".
            Some(glued) if !glued.is_empty() => (said[0], start) = (glued, at),
            _ => {
                said.remove(0);
                if said.first() == Some(&"on") {
                    said.remove(0);
                    start += 1;
                }
            }
        }
        let name = without_articles(&said);
        start += said.len() - name.len();
        // "Click", and they look at it. "Click this" is as clear, when nothing else follows.
        if let Some(looked_at) = self.looked_at.as_ref().filter(|_| name.len() == said.len()) {
            let what = name.iter().take_while(|word| words::POINTING.contains(word)).count();
            if name[what..].iter().all(|word| words::TAILS.contains(word)) {
                if looked_at.is_risky() {
                    return Found::AI;
                }
                let from = if what == 0 { Moment::Pause } else { Moment::Breath };
                return Found::One { reflex: Reflex::click(looked_at), end: start + name.len(), from };
            }
        }
        let Some(things) = &self.things else { return Found::NEEDS_THINGS };
        let Some(first) = name.first() else { return Found::MORE };
        if words::VAGUE.contains(first) {
            return Found::AI;
        }
        // The longest name counts, since a name can have an "and" in it.
        let mut found = (1..=name.len().min(8)).rev().map(|count| {
            let is_whole = count == name.len();
            let is_order = name[count..].iter().all(|word| words::TAILS.contains(word));
            thing(&name[..count], things, None, start + count, is_whole, is_order)
        });
        found.find(|found| !matches!(found, Found::Not(Rest::Ai))).unwrap_or(Found::AI)
    }

    /// "Send it", when there is something to send and one button for it.
    fn send(&self, said: &[&str], at: usize) -> Found {
        if !sends_it(said) {
            return Found::AI;
        }
        let Some(things) = &self.things else { return Found::NEEDS_THINGS };
        let is_button = |thing: &&Thing| thing.enabled && thing.role == "button" && sends(&thing.label);
        let buttons: Vec<&Thing> = things.iter().map(|seen| &seen.thing).filter(is_button).collect();
        match buttons[..] {
            [only] if has_draft(things) => {
                Found::One { reflex: Reflex::click(only), end: at + said.len(), from: Moment::Over }
            }
            _ => Found::AI,
        }
    }

    fn type_text(&self, words: &[Word], at: usize, moment: Moment) -> Found {
        // Nobody knows before the end how long the text is.
        if moment < Moment::Over {
            let looks = self.things.is_none() && moment == Moment::Pause;
            return if looks { Found::NEEDS_THINGS } else { Found::MORE };
        }
        let Some(things) = &self.things else { return Found::NEEDS_THINGS };
        let mut rest = &words[at + 1..];
        // "Type I am late and send it": the last words are the second command, which comes when the text is there.
        if let Some(link) = rest.iter().rposition(Word::is_link)
            && sends_it(&rest[link + 1..].iter().map(|word| word.plain.as_str()).collect::<Vec<_>>())
        {
            let links = rest[..link].iter().rev().take_while(|word| word.is_link()).count();
            rest = &rest[..link - links];
        }
        for (i, _) in rest.iter().enumerate().filter(|(_, word)| word.is_link()) {
            // "... and press Enter" is a second command. Whether it is one, the AI knows better.
            let next = rest[i + 1..].iter().find(|word| !word.is_link()).map_or("", |word| word.plain.as_str());
            if words::VERBS.contains(&next) || is_risky(next) {
                return Found::AI;
            }
        }
        let has_one = |of: &[&str]| rest.iter().rev().take(4).any(|word| of.contains(&word.plain.as_str()));
        let names_a_place = has_one(words::PLACES) && has_one(&["in", "into", "to"]);
        let is_open = |seen: &&Seen| !seen.said.iter().any(|word| words::SECRETS.contains(&word.as_str()));
        let field = field(things).filter(is_open);
        if rest.is_empty() || names_a_place || field.is_none() {
            return Found::AI;
        }
        let end = at + 1 + rest.len();
        let text = words::as_text(rest);
        let done = format!("typed “{text}”");
        Found::One { reflex: Reflex::new(Deed::Type(text), "Typing", &done), end, from: Moment::Over }
    }

    fn shortcut(&self, said: &[&str]) -> Option<&'static Shortcut> {
        let all = words::SHORTCUTS.iter().filter(|shortcut| starts(said, &shortcut.phrase));
        let longest = all.max_by_key(|shortcut| shortcut.phrase.len())?;
        // And "next step" can be one of what the AI is doing.
        let means_what_was_done =
            longest.phrase.len() > 1 && (longest.phrase[0] == "undo" || longest.phrase == ["next", "step"]);
        (!self.has_acted || !means_what_was_done).then_some(longest)
    }
}

impl Reflex {
    fn new(deed: Deed, doing: &str, done: &str) -> Reflex {
        Reflex { deed, doing: doing.into(), done: done.into(), goes_on: false, says: None }
    }

    pub fn click(thing: &Thing) -> Reflex {
        if thing.label.is_empty() {
            let done = format!("clicked a {} without a name", thing.role);
            return Reflex::new(Deed::Click(thing.clone()), "Clicking", &done);
        }
        let is_long = thing.label.chars().count() > 40;
        let short: String = thing.label.chars().take(38).collect();
        let name = if is_long { format!("{short}…") } else { thing.label.clone() };
        Reflex::new(Deed::Click(thing.clone()), &format!("Clicking {name}"), &format!("clicked “{name}”"))
    }
}

/// The words after a verb, taken one phrase after the other.
struct Rested<'a> {
    said: &'a [&'a str],
    next: usize,
}

impl Rested<'_> {
    fn has(&mut self, phrase: &str) -> bool {
        let phrase: Vec<&str> = phrase.split(' ').collect();
        let is_next = starts(&self.said[self.next..], &phrase);
        if is_next {
            self.next += phrase.len();
        }
        is_next
    }
}

fn without_articles<'a, 'b>(words: &'a [&'b str]) -> &'a [&'b str] {
    let articles = words.iter().take_while(|word| words::ARTICLES.contains(word)).count();
    &words[articles..]
}

/// The command before the word `end` is complete: something new begins there.
fn is_settled(words: &[Word], end: usize, moment: Moment, from: Moment) -> bool {
    if !words[end].is_link() && !words[end - 1].ends {
        return false;
    }
    let next = end + words[end..].iter().take_while(|word| word.is_link()).count();
    // The newest word can still change as long as somebody speaks.
    let is_sure = moment > Moment::Speaking || next + 1 < words.len() || end + 1 < words.len();
    let Some(next) = words.get(next).filter(|_| is_sure) else { return false };
    if words::TURNS.contains(&next.plain.as_str()) {
        return false;
    }
    // "Go back and forth" is no command, "go back and open Notes" is.
    from < Moment::Pause || words::VERBS.contains(&next.plain.as_str())
}

/// "Send it", "send the message please", and nothing else.
fn sends_it(said: &[&str]) -> bool {
    let [verb, what @ ..] = said else { return false };
    let what: Vec<&str> = what.iter().copied().filter(|word| !words::TAILS.contains(word)).collect();
    let all = ["", "it", "this", "that", "the message", "my message", "this message"];
    *verb == "send" && all.contains(&what.join(" ").as_str())
}

const FIELDS: [&str; 5] = ["field", "combobox", "text", "textarea", "editor"];

/// The field that has the keyboard. The engine calls more than that focused: the chosen tab of a browser too.
fn field(things: &[Seen]) -> Option<&Seen> {
    things.iter().find(|seen| seen.thing.focused && FIELDS.contains(&seen.thing.role.as_str()))
}

/// The person is in a field, and something is written there.
fn has_draft(things: &[Seen]) -> bool {
    let text = field(things).and_then(|field| field.thing.value.as_ref());
    text.is_some_and(|text| !text.trim().is_empty())
}

/// The one thing with this name. Not when there are two, or another one that sounds nearly like it. `is_order`: the person says
/// nothing else than that it is to be clicked.
fn thing(name: &[&str], things: &[Seen], roles: Option<&[&str]>, end: usize, is_whole: bool, is_order: bool) -> Found {
    let (mut name, mut kind) = (name, None);
    if let [before @ .., last] = name
        && !before.is_empty()
        && let Some((_, known)) = words::KINDS.iter().find(|(said, _)| said == last)
    {
        (name, kind) = (before, Some(*known));
    }
    if name.is_empty() {
        return Found::AI;
    }
    let labels = || things.iter().filter(|seen| seen.thing.enabled && !seen.thing.label.is_empty());
    let mut same: Vec<&Thing> = labels().filter(|seen| is_same(name, &seen.said)).map(|seen| &seen.thing).collect();
    if let Some(kind) = kind
        && same.iter().any(|thing| thing.role == kind)
    {
        same.retain(|thing| thing.role == kind);
    }
    if let Some(roles) = roles {
        same.retain(|thing| roles.contains(&thing.role.as_str()));
    }
    let is_begun = || labels().any(|seen| seen.said.len() > name.len() && starts(&seen.said, name));
    let Some(first) = same.first() else {
        return if roles.is_none() && is_whole && is_begun() { Found::MORE } else { Found::AI };
    };
    // A button and the text on it are one thing.
    let best = *same.iter().find(|thing| words::PRESSED.contains(&thing.role.as_str())).unwrap_or(first);
    let is_one = same.iter().all(|thing| is_inside(thing, best) || is_inside(best, thing));
    if !is_one || labels().any(|seen| is_near(name, &seen.said)) {
        return Found::AI;
    }
    let is_risky = is_risky(&best.label) || is_risky(&name.join(" "));
    if is_risky {
        let is_allowed = may_be_ordered(&best.label) && (!sends(&best.label) || has_draft(things));
        if !is_order || best.role != "button" || !is_allowed {
            return Found::AI;
        }
    }
    let goes_on = is_whole && kind.is_none() && is_begun();
    let from = if goes_on || is_risky { Moment::Over } else { Moment::Breath };
    Found::One { reflex: Reflex::click(best), end, from }
}

fn is_inside(a: &Thing, b: &Thing) -> bool {
    (a.x - b.x).abs() <= b.w / 2.0 && (a.y - b.y).abs() <= b.h / 2.0
}

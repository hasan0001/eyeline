//! The orders that everybody gives in much the same words. Whatever is not certain is none of them.

use super::sites::{self, Site};
use super::words::{self, Word, begins, could_be, has};
use super::{Front, World};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// What one part of a sentence asks for.
#[derive(Clone)]
pub struct Order {
    pub steps: Vec<Value>,
    /// "Opening YouTube", for the eye to show, and "opened YouTube", for the AI.
    pub doing: String,
    pub done: String,
    /// The word after it.
    pub end: usize,
    /// It ends with a name or with free words, so the next words may belong to it.
    pub is_open: bool,
    pub leads: Leads,
    /// The site that it searches.
    pub searches: Option<&'static str>,
}

/// What a "search for" after it is about.
#[derive(Clone, Copy, Default)]
pub enum Leads {
    #[default]
    Nowhere,
    NewTab,
    Site(&'static Site),
}

pub enum Try {
    One(Order),
    /// It could become an order.
    More,
    /// None, and what the AI may want to know about it.
    No(Option<String>),
}

const NO: Try = Try::No(None);

/// One sentence, and where it is said.
pub struct Reader<'a> {
    pub text: &'a str,
    pub words: &'a [Word],
    pub is_over: bool,
    pub world: &'a dyn World,
    /// "In Helium, ..." and "On YouTube, ..." hold for all of the sentence.
    pub app: Option<String>,
    pub site: Option<&'static Site>,
}

impl Reader<'_> {
    /// The order that begins at this word. Without `may_look` nobody looks for a file.
    pub fn order(&self, at: usize, before: Leads, may_look: bool) -> Try {
        // "On YouTube, ..." is about what is there.
        if self.site.is_some() {
            return self.search(at, before);
        }
        let ways: [&dyn Fn() -> Try; 5] =
            [&|| self.key(at), &|| self.search(at, before), &|| self.address(at), &|| self.site_named(at), &|| {
                if may_look { self.file(at) } else { NO }
            }];
        let (mut more, mut hint) = (false, None);
        for way in ways {
            match way() {
                Try::One(order) => return Try::One(order),
                Try::More => more = true,
                Try::No(told) => hint = hint.or(told),
            }
        }
        if more && !self.is_over { Try::More } else { Try::No(hint) }
    }

    fn front(&self) -> Option<&Front> {
        self.world.front()
    }

    /// The browser that is meant: the one that was named, else the one in front.
    fn browser(&self) -> Option<&str> {
        let front = || self.front().filter(|front| front.is_browser).map(|front| front.name.as_str());
        self.app.as_deref().or_else(front)
    }

    /// The browser in front, if it shows an empty new tab and is the one that is meant.
    fn new_tab(&self) -> Option<&str> {
        let front = self.front().filter(|front| front.is_browser && front.is_new_tab)?;
        self.app.as_deref().is_none_or(|app| app.eq_ignore_ascii_case(&front.name)).then_some(&front.name)
    }

    /// Show a page. In an empty new tab `typed` goes into the address field, everywhere else a new tab opens.
    fn visit(&self, url: &str, typed: &str) -> Vec<Value> {
        if let Some(browser) = self.new_tab() {
            return vec![json!({"type": "type", "text": format!("{typed}\n"), "app": browser})];
        }
        let mut step = json!({"type": "open", "url": url, "front": true});
        if let Some(browser) = self.browser() {
            step["app"] = browser.into();
        }
        vec![step]
    }

    /// Where free words that begin here end: at the end of the sentence, or where another order begins beyond doubt. None if
    /// that is not clear.
    fn blank(&self, from: usize) -> Option<usize> {
        let words = self.words;
        let asks = has(words::ASKS, &words.get(from)?.plain);
        for at in from + 1..words.len() {
            let (is_after_sign, links) = (words[at - 1].ends, words::links(&words[at..]));
            if !is_after_sign && links == 0 {
                continue;
            }
            let next = at + links;
            let Some(word) = words.get(next) else { return Some(at) };
            let is_verb = has(words::VERBS, &word.plain);
            if !is_verb {
                let is_other = words[at - 1].ends_sentence
                    || has(words::ASKS, &word.plain)
                    || has(words::TURNS, &word.plain)
                    || ["i", "we", "you", "im"].contains(&word.plain.as_str());
                if is_other {
                    return None;
                }
                continue;
            }
            let points = words.get(next + 1).is_some_and(|word| has(words::POINTS, &word.plain));
            let is_known = || matches!(self.order(next, Leads::Nowhere, false), Try::One(_));
            // "How to cut and paste" is one question, whatever its verbs are.
            let is_clear = if asks { is_after_sign && links > 0 && points } else { points || is_known() };
            return is_clear.then_some(at);
        }
        Some(words.len())
    }

    /// Whether the words end where the sentence does and it still goes on.
    fn goes_on(&self, to: usize) -> bool {
        !self.is_over && to == self.words.len()
    }

    /// What somebody wants to have searched, as they said it. None if it means something that only the picture, the talk or
    /// some thought can tell.
    fn query(&self, from: usize, to: usize) -> Option<&str> {
        let mut words = &self.words[from..to];
        // "Thanks" and "now" can be a part of it, a "please" at the end hardly ever.
        if let [rest @ .., before, last] = words
            && last.plain == "please"
            && !["say", "spell", "write", "word", "called", "than", "mean"].contains(&before.plain.as_str())
        {
            words = &words[..rest.len() + 1];
        }
        let first = &words.first()?.plain;
        let asks = has(words::ASKS, first);
        let is_near = |i: usize| i > 0 && ["near", "around"].contains(&words[i - 1].plain.as_str());
        let is_bad = |(i, word): (usize, &Word)| {
            let word = word.plain.as_str();
            has(words::REFERS, word)
                || has(words::TAKES_BACK, word)
                || has(TOLD, word)
                || (!asks && (has(words::TURNS, word) || has(STATES, word) || has(PERSONAL, word)) && !is_near(i))
        };
        let last = &words.last()?.plain;
        let is_no_name = has(words::SMALL, first) || has(words::VAGUE, first) || words::articles(words) == words.len();
        let ends_badly = has(CONTROLS, last)
            || has(words::DANGLES, last)
            || ["one", "ones", "thing", "things"].contains(&last.as_str());
        let is_good = words.len() <= 20 && !(is_no_name && !asks) && !ends_badly;
        (is_good && !words.iter().enumerate().any(is_bad)).then(|| words::said(self.text, words))
    }

    fn search(&self, at: usize, before: Leads) -> Try {
        let said = &self.words[at..];
        if let Some(count) = begins(said, ON_THE_PAGE) {
            return self.find_on_page(at + count, at + count);
        }
        if let Some(count) = begins(said, ON_THE_WEB) {
            return self.look_up(at + count, None);
        }
        if let Some(count) = begins(said, &["search", "search on", "search in"])
            && let Some((site, more)) = sites::named(&said[count..])
            && said.get(count + more).is_some_and(|word| word.plain == "for")
        {
            return self.look_up(at + count + more + 1, Some(site));
        }
        if said.first().is_some_and(|word| word.plain == "google") {
            let Some(next) = said.get(1) else { return Try::More };
            let states = |word: &str| has(STATES, word) || has(NARRATES, word) || has(OF_GOOGLE, word);
            let is_verb = states(&next.plain) || next.plain.ends_with("ed");
            // "Google, open the door."
            return if is_verb || said[0].ends { NO } else { self.look_up(at + 1, None) };
        }
        let Some(count) = begins(said, &["search for", "look up", "find"]) else {
            let could = could_be(said, ON_THE_WEB) || could_be(said, ON_THE_PAGE) || could_be(said, &["search for x"]);
            // "Search YouTube".
            let is_search = said.first().is_some_and(|word| word.plain == "search") && said.len() < 4;
            return if could || is_search { Try::More } else { NO };
        };
        let from = at + count;
        if from == self.words.len() {
            return Try::More;
        }
        let Some(end) = self.blank(from) else { return NO };
        // "Search for cats on YouTube, please."
        let mut to = end;
        while to > from && (1..=3.min(to - from)).any(|n| words::tail(&self.words[to - n..to]) == n) {
            to -= 1;
        }
        // "How to rank on Google" and "who is online" are asked as they are.
        let asks = has(words::ASKS, &self.words[from].plain);
        let place = |k: &usize| has(&["on", "in", "at"], &self.words[*k].plain).then_some(k + 1);
        for name in (from + 1..to).filter_map(|k| place(&k)) {
            let rest = &self.words[name..to];
            if begins(rest, &["this page", "the page", "this website", "this site"]) == Some(rest.len()) {
                return self.find_on_page(from, name - 1).ending_at(end);
            }
            if said[0].plain == "find" {
                continue;
            }
            let web = begins(rest, &["the web", "the internet", "the net", "google", "the web for me"]);
            if web == Some(rest.len()) && !rest.is_empty() {
                return self.searched(from, if asks { to } else { name - 1 }, None).ending_at(end);
            }
            if let Some((site, count)) = sites::named(rest)
                && count == rest.len()
            {
                return if asks { NO } else { self.searched(from, name - 1, Some(site)).ending_at(end) };
            }
        }
        if said[0].plain == "find" {
            return if self.goes_on(end) && self.browser().is_some() && self.words.len() - at < 8 {
                Try::More
            } else {
                NO
            };
        }
        if to - from > 1 && self.words[to - 1].plain == "online" {
            return self.searched(from, if asks { to } else { to - 1 }, None).ending_at(end);
        }
        let of = |site: &'static Site| site.search.map(|_| site);
        match (self.site, before) {
            (Some(site), _) | (None, Leads::Site(site)) => match of(site) {
                Some(site) => self.searched(from, end, Some(site)),
                None => NO,
            },
            _ if matches!(before, Leads::NewTab) || self.app.is_some() || self.new_tab().is_some() => {
                self.searched(from, end, None)
            }
            // The place may still come.
            _ if self.goes_on(end) && self.query(from, end).is_some() => Try::More,
            _ => NO,
        }
    }

    /// The rest of a sentence that began with "search the web for".
    fn look_up(&self, from: usize, site: Option<&'static Site>) -> Try {
        if from == self.words.len() {
            return Try::More;
        }
        let Some(end) = self.blank(from) else { return NO };
        self.searched(from, end, site)
    }

    fn searched(&self, from: usize, to: usize, site: Option<&'static Site>) -> Try {
        let Some(query) = self.query(from, to) else {
            let dangles = self.words[from..to].last().is_none_or(|word| has(words::DANGLES, &word.plain));
            return if dangles && self.goes_on(to) { Try::More } else { NO };
        };
        let (url, shown) = match site.map(|site| (site.search, site.shown)) {
            // These two find words, not what somebody means: "the mail that Tom sent in March".
            Some((_, "Gmail" | "Google Drive")) if to - from > 2 => return NO,
            Some((Some(search), shown)) => (search, shown),
            Some((None, _)) => return NO,
            None => (sites::WEB, "the web"),
        };
        let url = format!("{url}{}", sites::encoded(query));
        // What looks like an address would be opened as one.
        let is_words = query.contains(' ') || !query.contains(['.', ':', '/']);
        let typed = if site.is_none() && is_words { query } else { url.as_str() };
        Try::One(Order {
            steps: self.visit(&url, typed),
            doing: format!("Searching {shown} for {query}"),
            done: format!("searched {shown} for {query:?}"),
            end: to,
            is_open: true,
            leads: Leads::Nowhere,
            searches: site.map(|site| site.shown),
        })
    }

    /// Only where Ctrl or Cmd and F searches the page for certain.
    fn find_on_page(&self, from: usize, to: usize) -> Try {
        // "Find the word refund on this page."
        let called = begins(self.words.get(from..).unwrap_or_default(), &["the word", "the words", "the text"]);
        let from = from + called.unwrap_or(0);
        let to = if from < to { Some(to) } else { self.blank(from.min(self.words.len() - 1)) };
        let front = self.front().filter(|front| front.is_browser && !front.is_new_tab && self.app.is_none());
        let (Some(front), Some(to)) = (front, to) else { return NO };
        if from >= self.words.len() {
            return Try::More;
        }
        let Some(query) = self.query(from, to) else { return NO };
        let steps = vec![
            key("f", &[COMMAND], &front.name),
            json!({"type": "wait", "ms": 300, "app": front.name}),
            json!({"type": "type", "text": query, "app": front.name}),
        ];
        let (doing, done) = (format!("Finding {query}"), format!("searched the page for {query:?}"));
        Try::One(Order { steps, doing, done, end: to, is_open: true, leads: Leads::Nowhere, searches: None })
    }

    /// What the app in front does with a shortcut that means the same in it for certain.
    fn key(&self, at: usize) -> Try {
        let said = &self.words[at..];
        let meant = |known: &'static Key| Some((begins(said, known.says)?, known));
        let Some((count, known)) = KEYS.iter().filter_map(meant).max_by_key(|(count, _)| *count) else {
            let could = KEYS.iter().any(|known| could_be(said, known.says) && self.fits(known).is_some());
            // "Open" and "go to" are the beginning of nearly everything.
            return if could && said.len() > 1 { Try::More } else { NO };
        };
        let Some(app) = self.fits(known) else { return NO };
        let (doing, done) = (known.doing.to_string(), known.done.to_string());
        let is_new_tab = known.key == "t";
        let mut steps = vec![key(known.key, known.held, &app)];
        if is_new_tab && self.app.is_some() {
            steps.insert(0, json!({"type": "open_app", "app": app, "front": true}));
        }
        let leads = if is_new_tab { Leads::NewTab } else { Leads::Nowhere };
        Try::One(Order { steps, doing, done, end: at + count, is_open: false, leads, searches: None })
    }

    /// The app in which this shortcut goes, if it is one of those that know it.
    fn fits(&self, known: &Key) -> Option<String> {
        let front = self.front();
        let (name, is_browser) = match &self.app {
            Some(app) => (app.clone(), true),
            None => (front?.name.clone(), front?.is_browser),
        };
        let is_here = known.everywhere || cfg!(target_os = "macos");
        let is_known = known.apps.iter().any(|app| app.eq_ignore_ascii_case(&name));
        (is_here && if is_browser { known.browsers } else { is_known }).then_some(name)
    }

    /// After "open", "go to" and the like, how many words that took.
    fn verb(&self, at: usize, verbs: &[&str]) -> Option<usize> {
        let count = begins(&self.words[at..], verbs)?;
        (!self.words[at + count - 1].ends).then_some(at + count)
    }

    fn address(&self, at: usize) -> Try {
        let said = &self.words[at..];
        let Some(from) = self.verb(at, VISITS) else {
            return if could_be(said, VISITS) { Try::More } else { NO };
        };
        let Some(first) = self.words.get(from) else { return Try::More };
        let goes = !["open", "show", "launch", "pull", "bring"].contains(&said[0].plain.as_str());
        let raw = &self.text[first.from..first.to];
        let (address, mut end) = match written(raw, goes) {
            Some(address) => {
                (address, from + self.words[from..].iter().take_while(|word| word.from == first.from).count())
            }
            None => match spoken(&self.words[from..], goes) {
                Some((address, count)) => (address, from + count),
                None => return NO,
            },
        };
        let host = address.split("://").last().and_then(|rest| rest.split('/').next()).unwrap_or_default();
        // "Paint.net" is a program.
        if self.world.is_app(host) {
            return NO;
        }
        let shown = address.split("://").last().unwrap_or_default().trim_end_matches('/').to_string();
        let Some(app) = self.in_browser(&mut end) else { return NO };
        let steps = Reader { app: app.or_else(|| self.app.clone()), ..*self }.visit(&address, &shown);
        let (doing, done) = (format!("Opening {shown}"), format!("opened {shown} in a new tab"));
        Try::One(Order { steps, doing, done, end, is_open: true, leads: Leads::Nowhere, searches: None })
    }

    fn site_named(&self, at: usize) -> Try {
        let Some(verb) = self.verb(at, VISITS) else { return NO };
        let from = verb + words::articles(&self.words[verb..]);
        let Some(rest) = self.words.get(from..).filter(|rest| !rest.is_empty()) else { return Try::More };
        let Some((site, count)) = sites::named(rest) else {
            let could = sites::SITES.iter().any(|site| could_be(rest, site.names));
            return if could { Try::More } else { NO };
        };
        let kind = begins(&rest[count..], &["website", "site", "web site", "homepage", "home page"]).unwrap_or(0);
        let mut end = from + count + kind;
        let before = end;
        let Some(app) = self.in_browser(&mut end) else { return NO };
        // Whoever has the app means that, and the eye knows it better.
        let is_app =
            kind == 0 && end == before && site.names.iter().chain([&site.shown]).any(|name| self.world.is_app(name));
        if is_app {
            return NO;
        }
        let typed = site.url.split("://").last().unwrap_or_default().trim_end_matches('/');
        let steps = Reader { app: app.or_else(|| self.app.clone()), ..*self }.visit(site.url, typed);
        let (doing, done) = (format!("Opening {}", site.shown), format!("opened {} in a new tab", site.shown));
        Try::One(Order { steps, doing, done, end, is_open: true, leads: Leads::Site(site), searches: None })
    }

    /// "In Safari", "in a new tab" behind the name of a page. `None` if it is another app.
    fn in_browser(&self, end: &mut usize) -> Option<Option<String>> {
        let rest = &self.words[*end..];
        if let Some(count) =
            begins(rest, &["in a new tab", "in the browser", "in my browser", "on the web", "in a browser"])
        {
            *end += count;
            return Some(None);
        }
        if !rest.first().is_some_and(|word| has(&["in", "with", "on"], &word.plain)) {
            return Some(None);
        }
        let (browser, count) = browser(&rest[1..], self.world)?;
        *end += 1 + count;
        Some(Some(browser))
    }

    fn file(&self, at: usize) -> Try {
        let said = &self.words[at..];
        // No browser was meant for a file.
        let Some(verb) = self.verb(at, SHOWS).filter(|_| self.app.is_none()) else {
            return if could_be(said, SHOWS) { Try::More } else { NO };
        };
        let mut from = verb + words::articles(&self.words[verb..]);
        if from >= self.words.len() {
            return Try::More;
        }
        let has_article = from > verb;
        let Some(end) = self.blank(from) else { return NO };
        let mut to = end - trailing(&self.words[from..end]);
        // "In Finder" at the end, unless the name itself has it.
        let mut app = None;
        let kind = |word: &Word| KINDS.iter().find(|(says, _)| *says == word.plain).map(|(_, kind)| *kind);
        for k in (from + 1..to).filter(|k| has(&["in", "with", "using"], &self.words[*k].plain)) {
            let name = words::said(self.text, &self.words[k + 1..to]);
            if to - k <= 4 && !name.is_empty() && self.world.is_app(name) {
                (app, to) = (Some(name.to_string()), k);
                break;
            }
        }
        let of_kind = if let Some(kind) = kind(&self.words[from]) {
            from += 1;
            if self.words.get(from).is_some_and(|word| ["called", "named"].contains(&word.plain.as_str())) {
                from += 1;
            }
            Some(kind)
        } else if to > from + 1
            && let Some(kind) = kind(&self.words[to - 1])
        {
            to -= 1;
            Some(kind)
        } else {
            None
        };
        if from >= to {
            return if self.goes_on(end) { Try::More } else { NO };
        }
        let name = &self.words[from..to];
        let is_plain = ["open", "pull", "bring"].contains(&said[0].plain.as_str());
        if !is_name(name) || (of_kind.is_none() && !(is_plain && is_bare_name(name, has_article))) {
            return NO;
        }
        let shown = words::said(self.text, name);
        if of_kind.is_none() && self.world.is_app(shown) {
            return NO;
        }
        self.found(shown, of_kind, app, end)
    }

    fn found(&self, name: &str, kind: Option<Kind>, app: Option<String>, end: usize) -> Try {
        let found = self.world.files(name);
        let fits = |path: &&PathBuf| kind.unwrap_or(Kind::Known).fits(path, self.world.is_folder(path));
        let exact = found.ranks[..2].iter().map(|paths| paths.iter().filter(fits).collect::<Vec<_>>());
        let exact = exact.into_iter().find(|paths| !paths.is_empty()).unwrap_or_default();
        let [path] = exact[..] else {
            let near: Vec<_> = found.ranks.iter().flatten().filter(fits).take(4).collect();
            if near.is_empty() {
                return NO;
            }
            // The name may go on.
            return if self.goes_on(end) { Try::More } else { Try::No(Some(could_be_meant(&near))) };
        };
        if !found.is_all {
            // There was no time to see whether others are called so too.
            return Try::No(Some(could_be_meant(&[path])));
        }
        let shown = path.file_name().unwrap_or_default().to_string_lossy();
        let mut step = json!({"type": "open", "path": path, "front": true});
        if let Some(app) = app {
            step["app"] = app.into();
        }
        let what = if self.world.is_folder(path) { "the folder" } else { "the file" };
        Try::One(Order {
            steps: vec![step],
            doing: format!("Opening {shown}"),
            done: format!("opened {what} {}", path.display()),
            end,
            is_open: true,
            leads: Leads::Nowhere,
            searches: None,
        })
    }
}

impl Try {
    fn ending_at(mut self, end: usize) -> Try {
        if let Try::One(order) = &mut self {
            order.end = end;
        }
        self
    }
}

/// So many of the last words are only politeness.
fn trailing(words: &[Word]) -> usize {
    (1..=words.len().min(5)).rev().find(|n| words::tail(&words[words.len() - n..]) == *n).unwrap_or(0)
}

fn could_be_meant(paths: &[&PathBuf]) -> String {
    let mut told =
        String::from("(Nothing was opened yet, as it is not certain which is meant. By their names it could be: ");
    for (i, path) in paths.iter().enumerate() {
        let path = path.display().to_string();
        if told.len() + path.len() > 480 {
            break;
        }
        told += if i > 0 { " | " } else { "" };
        told += &path;
    }
    told + ")"
}

/// Words that a file or folder can be called, and that do not point at something on the screen or in the talk.
fn is_name(name: &[Word]) -> bool {
    let is_bad = |word: &Word| {
        let word = word.plain.as_str();
        has(words::REFERS, word) || has(words::MOMENT, word) || has(words::TURNS, word) || has(STATES, word)
    };
    let first = &name[0].plain;
    let is_start = has(words::SMALL, first) || has(words::VAGUE, first) || has(words::ASKS, first);
    name.len() <= 12 && !is_start && !name.iter().any(is_bad) && !has(CONTROLS, &name[name.len() - 1].plain)
}

/// Without the word "folder" or "file" a name must be more than one word of everyday life: "open the door".
fn is_bare_name(name: &[Word], has_article: bool) -> bool {
    let is_everyday = |word: &Word| has(EVERYDAY, &word.plain) || has(words::VERBS, &word.plain);
    if name.len() == 1 { !has_article && !is_everyday(&name[0]) } else { !name.iter().all(is_everyday) }
}

/// The browser whose name stands here, as the system calls it, and how many words that takes.
pub fn browser(words: &[Word], world: &dyn World) -> Option<(String, usize)> {
    let fits = BROWSERS.iter().filter_map(|(says, called)| Some((begins(words, says)?, called)));
    let (count, called) = fits.max_by_key(|(count, _)| *count)?;
    called.iter().find(|name| world.is_app(name)).map(|name| (name.to_string(), count))
}

pub fn is_browser(app: &str) -> bool {
    BROWSERS.iter().flat_map(|(_, called)| *called).any(|name| name.eq_ignore_ascii_case(app))
}

/// An address as it is written: "example.com/path". `goes`: somebody goes there, so it is no file.
fn written(raw: &str, goes: bool) -> Option<String> {
    let bare = raw.trim_matches(['"', '“', '”', '\'', ',', '.', '?', '!', ';', ':', '(', ')']);
    let lower = bare.to_lowercase();
    let known = ["https://", "http://"].into_iter().find(|scheme| lower.starts_with(scheme));
    let rest = &bare[known.map_or(0, str::len)..];
    let (host, path) = rest.split_once('/').map_or((rest, None), |(host, path)| (host, Some(path)));
    let host = host.to_lowercase();
    let is_ended = known.is_some() || goes || host.starts_with("www.");
    let is_clean = path.is_none_or(|path| path.chars().all(|c| c.is_ascii_graphic() && !"<>\"'\\`{}|^".contains(c)));
    (is_host(&host, is_ended) && is_clean).then(|| {
        let path = path.map_or(String::new(), |path| format!("/{path}"));
        format!("{}{host}{path}", known.unwrap_or("https://"))
    })
}

/// The same as people say it: "example dot com slash foo".
fn spoken(words: &[Word], goes: bool) -> Option<(String, usize)> {
    let is = |at: usize, what: &str| words.get(at).is_some_and(|word| word.plain == what);
    let (mut address, mut at) = (words.first()?.plain.clone(), 1);
    while is(at, "dot") && words.get(at + 1).is_some() {
        address += &format!(".{}", words[at + 1].plain);
        at += 2;
    }
    if at == 1 || !is_host(&address, goes) {
        return None;
    }
    while is(at, "slash") && words.get(at + 1).is_some() {
        address += &format!("/{}", words[at + 1].plain);
        at += 2;
    }
    Some((format!("https://{address}"), at))
}

fn is_host(host: &str, is_ended: bool) -> bool {
    let parts: Vec<&str> = host.split('.').collect();
    let is_part = |part: &&str| {
        !part.is_empty() && part.len() < 64 && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    };
    let last = parts[parts.len() - 1];
    parts.len() > 1 && parts.iter().all(is_part) && (has(ENDINGS, last) || (is_ended && has(ALSO_FILES, last)))
}

fn key(key: &str, held: &[&str], app: &str) -> Value {
    json!({"type": "key", "key": key, "modifiers": held, "app": app})
}

/// What a file has to be.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Folder,
    File,
    Video,
    Picture,
    Pdf,
    Project,
    /// Without a word for it: a folder or a document, but no picture that happens to be called "front door".
    Known,
}

impl Kind {
    fn fits(self, path: &Path, is_folder: bool) -> bool {
        let end = path.extension().map(|end| end.to_string_lossy().to_lowercase()).unwrap_or_default();
        let end = end.as_str();
        let is_file = !is_folder && [DOCUMENTS, VIDEOS, PICTURES, SOUNDS, PROJECTS].iter().any(|ends| has(ends, end));
        match self {
            Kind::Folder => is_folder,
            Kind::File => is_file,
            Kind::Video => !is_folder && has(VIDEOS, end),
            Kind::Picture => !is_folder && has(PICTURES, end),
            Kind::Pdf => !is_folder && end == "pdf",
            Kind::Project => is_folder || has(PROJECTS, end),
            Kind::Known => is_folder || has(DOCUMENTS, end) || has(PROJECTS, end),
        }
    }
}

const KINDS: &[(&str, Kind)] = &[
    ("folder", Kind::Folder),
    ("directory", Kind::Folder),
    ("file", Kind::File),
    ("document", Kind::File),
    ("spreadsheet", Kind::File),
    ("presentation", Kind::File),
    ("pdf", Kind::Pdf),
    ("video", Kind::Video),
    ("picture", Kind::Picture),
    ("photo", Kind::Picture),
    ("image", Kind::Picture),
    ("project", Kind::Project),
];
#[rustfmt::skip]
const DOCUMENTS: &[&str] = &[
    "pdf", "doc", "docx", "txt", "md", "rtf", "pages", "xls", "xlsx", "csv", "numbers", "ppt", "pptx", "key", "odt", "ods", "odp",
    "epub",
];
const VIDEOS: &[&str] = &["mp4", "mov", "m4v", "mkv", "avi", "webm"];
const PICTURES: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "heic", "tif", "tiff", "bmp", "svg"];
const SOUNDS: &[&str] = &["mp3", "wav", "m4a", "aiff", "flac"];
const PROJECTS: &[&str] =
    &["psd", "ai", "aep", "prproj", "drp", "blend", "fig", "indd", "xd", "sketch", "fcpbundle", "logicx"];

const VISITS: &[&str] = &[
    "open",
    "open up",
    "go to",
    "go on",
    "visit",
    "launch",
    "pull up",
    "bring up",
    "take me to",
    "show me",
    "navigate to",
    "browse to",
];
const SHOWS: &[&str] = &["open", "open up", "go to", "pull up", "bring up", "take me to", "show me", "show"];
#[rustfmt::skip]
const ON_THE_WEB: &[&str] = &[
    "search the web for", "search the internet for", "search the net for", "search web for", "search internet for", "search google for",
    "search online for", "search on google for", "search on the web for", "search on the internet for", "search in google for",
    "do a google search for", "do a web search for", "google search for", "google for",
];
const ON_THE_PAGE: &[&str] =
    &["search this page for", "search the page for", "search on this page for", "search in this page for"];

/// Verbs that make a statement of the words: "Google is down", "issues are what I want".
#[rustfmt::skip]
const STATES: &[&str] = &[
    "is", "isnt", "are", "arent", "was", "wasnt", "were", "werent", "has", "hasnt", "have", "havent", "had", "does", "doesnt", "do",
    "dont", "did", "didnt", "will", "wont", "would", "wouldnt", "can", "cant", "could", "couldnt", "should", "shouldnt", "must",
    "may", "might",
];
/// What somebody tells about Google. After it nothing is looked up.
#[rustfmt::skip]
const NARRATES: &[&str] = &[
    "says", "said", "wants", "needs", "keeps", "kept", "shows", "gives", "gave", "thinks", "thought", "knows", "knew", "makes", "made",
    "uses", "owns", "sucks", "sends", "sent", "asks", "tells", "told", "takes", "took", "gets", "got", "goes", "went", "looks", "seems",
    "lets", "works", "blocks", "charges", "crashes", "freezes", "froze", "loads", "opens", "closes", "stops", "starts", "runs", "ran",
    "finds", "found", "pays", "paid", "hires", "buys", "bought", "sells", "sold", "tracks", "removes", "deletes", "changes", "hates",
    "loves", "lost", "broke", "shut", "cut", "left", "put", "just", "still", "also", "always", "never", "even", "really", "already",
    "probably", "maybe", "again", "too", "now", "then", "please", "by", "as", "at", "with", "has", "or", "and", "so", "because", "like",
    "results", "result", "company", "employees", "stock", "myself", "yourself", "itself", "about", "around",
];
/// What Google itself has, which is no search for it.
#[rustfmt::skip]
const OF_GOOGLE: &[&str] = &[
    "maps", "drive", "docs", "doc", "sheets", "sheet", "slides", "calendar", "mail", "chrome", "photos", "meet", "translate", "play",
    "earth", "keep", "ads", "ad", "analytics", "news", "cloud", "classroom", "home", "pay", "pixel", "search", "assistant", "account",
    "login", "images", "forms", "form", "workspace", "chat", "tasks", "contacts", "voice", "wallet", "gemini", "ai", "business",
    "trends", "fonts", "flights", "hotels", "shopping", "books", "scholar", "alerts", "sites", "tag", "fit", "one", "tv", "lens",
];
const PERSONAL: &[&str] = &["i", "im", "ive", "me", "my", "mine", "we", "us", "our", "you", "your", "youre", "yours"];
const TOLD: &[&str] = &["said", "told", "asked", "meant", "mentioned", "showed", "wrote", "sent"];
/// Things on a screen that are pressed, and no names.
#[rustfmt::skip]
const CONTROLS: &[&str] = &[
    "button", "buttons", "tab", "tabs", "menu", "menus", "field", "icon", "checkbox", "window", "windows", "dialog", "popup", "panel",
    "sidebar", "toolbar", "settings", "setting", "preferences", "options", "option", "link", "links", "row", "column", "cell",
    "explorer", "manager", "browser", "picker", "app", "apps", "application",
];
/// Words that people say without meaning a file, whatever is on their disk.
#[rustfmt::skip]
const EVERYDAY: &[&str] = &[
    "door", "doors", "bed", "sleep", "work", "home", "house", "school", "issues", "issue", "question", "questions", "mail", "mails",
    "email", "emails", "message", "messages", "note", "notes", "chat", "chats", "page", "pages", "file", "files", "folder", "folders",
    "document", "documents", "picture", "pictures", "photo", "photos", "video", "videos", "image", "images", "music", "song", "songs",
    "calendar", "camera", "inbox", "search", "result", "results", "comment", "comments", "post", "posts", "profile", "account", "list",
    "details", "map", "maps", "news", "weather", "help", "source", "sources", "letter", "mind", "eyes", "mouth", "box", "bottle", "front",
    "back", "side", "thing", "things", "project", "projects", "clip", "clips", "timeline", "ticket", "tickets", "task", "tasks", "report",
    "reports", "error", "errors", "terminal", "console", "finder", "desktop", "store", "cart", "wide", "sesame", "access", "air", "ai",
    "end", "minded", "to", "of", "for", "bank", "case", "cases", "position", "positions", "table", "gate", "garage", "fridge", "kitchen",
];
#[rustfmt::skip]
const ENDINGS: &[&str] = &[
    "com", "org", "net", "edu", "gov", "io", "dev", "co", "uk", "de", "fr", "es", "nl", "be", "ch", "eu", "us", "ca", "au", "in", "bd",
    "jp", "cn", "ru", "br", "mx", "se", "no", "dk", "fi", "info", "biz", "tv", "gg", "xyz", "online", "store", "shop", "tech", "blog",
    "news", "live", "fm", "at", "ie", "nz", "za", "kr", "pt", "gr", "cz", "ua", "tr", "ae", "sg", "hk", "pk", "id", "ph", "vn",
];
/// Endings of addresses that are endings of files as well.
const ALSO_FILES: &[&str] = &["ai", "app", "me", "so", "to", "ly", "it", "pl", "is", "page", "link", "site"];
#[rustfmt::skip]
const BROWSERS: &[(&[&str], &[&str])] = &[
    (&["chrome", "google chrome"], &["Google Chrome", "Chrome"]),
    (&["safari"], &["Safari"]),
    (&["firefox", "fire fox"], &["Firefox"]),
    (&["edge", "microsoft edge"], &["Microsoft Edge"]),
    (&["brave", "brave browser"], &["Brave Browser", "Brave"]),
    (&["helium"], &["Helium"]),
    (&["arc"], &["Arc"]),
    (&["opera"], &["Opera"]),
    (&["vivaldi"], &["Vivaldi"]),
    (&["chromium"], &["Chromium"]),
    (&["zen", "zen browser"], &["Zen", "Zen Browser"]),
];

const COMMAND: &str = if cfg!(target_os = "macos") { "meta" } else { "ctrl" };

struct Key {
    says: &'static [&'static str],
    key: &'static str,
    held: &'static [&'static str],
    doing: &'static str,
    done: &'static str,
    /// Where it does this for certain: in browsers, and in these apps.
    browsers: bool,
    apps: &'static [&'static str],
    /// Not only on macOS.
    everywhere: bool,
}

/// Apps that keep what is in a window, or ask before they close it.
#[rustfmt::skip]
const KEEPERS: &[&str] = &[
    "Finder", "Preview", "TextEdit", "Notes", "Calendar", "Mail", "Pages", "Numbers", "Keynote", "Microsoft Word", "Microsoft Excel",
    "Microsoft PowerPoint", "Photos", "Reminders", "Messages", "System Settings", "Contacts", "Maps",
];
#[rustfmt::skip]
const SAVERS: &[&str] = &[
    "TextEdit", "Preview", "Pages", "Numbers", "Keynote", "Microsoft Word", "Microsoft Excel", "Microsoft PowerPoint", "Adobe Photoshop",
    "Adobe Illustrator", "Adobe After Effects", "Adobe Premiere Pro", "DaVinci Resolve", "Blender", "Notepad", "Word", "Excel",
    "PowerPoint",
];
#[rustfmt::skip]
const PRINTERS: &[&str] = &[
    "TextEdit", "Preview", "Pages", "Numbers", "Keynote", "Microsoft Word", "Microsoft Excel", "Microsoft PowerPoint", "Notes",
    "Calendar", "Mail", "Photos", "Notepad", "Word", "Excel", "PowerPoint",
];
#[rustfmt::skip]
const KEYS: &[Key] = &[
    Key {
        says: &["new tab", "open new tab", "open a new tab", "make a new tab"],
        key: "t", held: &[COMMAND], doing: "Opening a new tab", done: "opened a new tab", browsers: true, apps: &[], everywhere: true,
    },
    Key {
        says: &["new window", "open new window", "open a new window", "make a new window"],
        key: "n", held: &[COMMAND], doing: "Opening a new window", done: "opened a new window", browsers: true,
        apps: &["Finder", "Terminal", "File Explorer"], everywhere: true,
    },
    Key {
        says: &["reload", "reload page", "reload the page", "reload this page", "refresh", "refresh page", "refresh the page", "refresh this page"],
        key: "r", held: &[COMMAND], doing: "Reloading", done: "reloaded the page", browsers: true, apps: &[], everywhere: true,
    },
    Key {
        says: &["save", "save the document", "save this document", "save the file", "save this file", "save the project", "save this project", "save my work"],
        key: "s", held: &[COMMAND], doing: "Saving", done: "pressed save", browsers: false, apps: SAVERS, everywhere: true,
    },
    Key {
        says: &["print", "print the page", "print this page", "print the document", "print this document", "open the print dialog", "show the print dialog"],
        key: "p", held: &[COMMAND], doing: "Opening the print dialog", done: "opened the print dialog", browsers: true, apps: PRINTERS, everywhere: true,
    },
    Key {
        says: &["close window", "close this window"],
        key: "w", held: &[COMMAND], doing: "Closing the window", done: "closed the window", browsers: false, apps: KEEPERS, everywhere: false,
    },
    Key {
        says: &["minimise", "minimize", "minimise the window", "minimize the window", "minimise this window", "minimize this window", "minimise window", "minimize window"],
        key: "m", held: &[COMMAND], doing: "Minimising the window", done: "minimised the window", browsers: true, apps: KEEPERS, everywhere: false,
    },
    Key {
        says: &["full screen", "fullscreen", "go full screen", "enter full screen", "make the window full screen", "make this window full screen"],
        key: "f", held: &["ctrl", "meta"], doing: "Full screen", done: "switched full screen", browsers: false, apps: KEEPERS, everywhere: false,
    },
    Key {
        // The film in a page can be meant otherwise.
        says: &["make the window full screen", "make this window full screen", "make the browser full screen"],
        key: "f", held: &["ctrl", "meta"], doing: "Full screen", done: "switched full screen", browsers: true, apps: KEEPERS, everywhere: false,
    },
];

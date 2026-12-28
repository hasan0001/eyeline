//! The orders that everybody gives in much the same words. Whatever is not certain is none of them.

use super::sites::{self, Site};
use super::words::{self, Word, begins, could_be, has};
use super::{Front, World};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// What one part of a sentence asks for.
#[derive(Clone, Default)]
pub struct Order {
    pub steps: Vec<Value>,
    /// "Opening YouTube", for the eye to show, and "opened YouTube", for the AI.
    pub doing: String,
    pub done: String,
    /// The word after it.
    pub end: usize,
    /// It ends with a name or with free words, so the next words may belong to it.
    pub is_open: bool,
    /// Whatever else is said is about it, and only the AI can do both: "reply to this and say that I am late".
    pub is_whole: bool,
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
        // "Open a new tab with YouTube" comes before "open a new tab".
        let ways: [&dyn Fn() -> Try; 7] = [
            &|| self.address(at),
            &|| self.site_named(at),
            &|| self.key(at),
            &|| self.media(at),
            &|| self.program(at),
            &|| self.search(at, before),
            &|| if may_look { self.file(at) } else { NO },
        ];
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
            // "Search the web for cats, thanks."
            if is_after_sign && next + words::tail(&words[next..]) == words.len() {
                return Some(at);
            }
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
            // "Search the web for copy and paste."
            let is_known = || match self.order(next, Leads::Nowhere, false) {
                Try::One(order) => is_after_sign || order.end > next + 1,
                _ => false,
            };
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
        // "Google cats for me", but not "what is best for me".
        if let [rest @ .., before, last] = words
            && (before.plain.as_str(), last.plain.as_str(), asks) == ("for", "me", false)
        {
            words = rest;
        }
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
        let said = words::said(self.text, words);
        // Somebody has thought in the middle of it, and "um" would be searched for.
        let is_all = words::split(said).len() == words.len();
        (is_good && is_all && !words.iter().enumerate().any(is_bad)).then_some(said)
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
        if let Some(count) = begins(said, &["ask? google"]) {
            let Some(next) = said.get(count) else { return Try::More };
            let states = |word: &str| has(STATES, word) || has(NARRATES, word) || has(OF_GOOGLE, word);
            let is_past = next.plain.ends_with("ed") && !has(NO_PAST, &next.plain);
            let is_verb = states(&next.plain) || is_past;
            // "Ask Google nicely."
            let is_question = has(words::ASKS, &next.plain) || has(words::ARTICLES, &next.plain);
            // "Google, open the door."
            let is_none = is_verb || said[count - 1].ends || (count > 1 && !is_question);
            return if is_none { NO } else { self.look_up(at + count, None) };
        }
        let could = could_be(said, ON_THE_WEB) || could_be(said, ON_THE_PAGE) || could_be(said, LOOKS);
        let verb = said.first().map_or("", |word| word.plain.as_str());
        let count = begins(said, LOOKS).map(|count| (count, false));
        // "Search YouTube".
        if !self.is_over && (could || (count.is_none() && verb == "search" && said.len() < 4)) {
            return Try::More;
        }
        // "Find cats on YouTube", but "find the comments on YouTube" are there already.
        let count = count.or_else(|| begins(said, LOOSE).map(|count| (count, true)));
        let Some((count, is_loose)) = count.filter(|(count, _)| !said[count - 1].ends) else { return NO };
        let from = at + count;
        if from == self.words.len() {
            return Try::More;
        }
        let Some(end) = self.blank(from) else { return NO };
        // "Search for cats on YouTube, please."
        let to = end - trailing(&self.words[from..end]);
        // "How to rank on Google" and "who is online" are asked as they are.
        let asks = has(words::ASKS, &self.words[from].plain);
        let place = |k: &usize| has(&["on", "in", "at"], &self.words[*k].plain).then_some(k + 1);
        for name in (from + 1..to).filter_map(|k| place(&k)) {
            let rest = &self.words[name..to];
            if begins(rest, &["this page", "the page", "this website", "this site"]) == Some(rest.len()) {
                return self.find_on_page(from, name - 1).ending_at(end);
            }
            if is_loose && !self.is_new_to_them(from, name - 1, verb) {
                continue;
            }
            let web = begins(rest, &["the web", "the internet", "the net", "google", "the web for me"]);
            if web == Some(rest.len()) && !rest.is_empty() && (verb != "find" || rest.len() == 1) {
                return self.searched(from, if asks { to } else { name - 1 }, None).ending_at(end);
            }
            if let Some((site, count)) = sites::named(rest)
                && count == rest.len()
            {
                let is_theirs = is_loose && verb != "search" && has(OF_THEIR_OWN, site.shown);
                return if asks || is_theirs { NO } else { self.searched(from, name - 1, Some(site)).ending_at(end) };
            }
        }
        if begins(&self.words[from..], CALLED).is_some() {
            return self.find_on_page(from, end);
        }
        if is_loose {
            let site = match (self.site, before) {
                (Some(site), _) | (None, Leads::Site(site)) => Some(site),
                _ => None,
            };
            let is_new = self.is_new_to_them(from, end, verb);
            let may_search =
                |site: &&Site| site.search.is_some() && (verb == "search" || !has(OF_THEIR_OWN, site.shown));
            return match site.filter(may_search) {
                Some(site) if is_new => self.searched(from, end, Some(site)),
                None if is_new && verb == "search" && matches!(before, Leads::NewTab) => self.searched(from, end, None),
                _ if self.goes_on(end) && self.browser().is_some() && self.words.len() - at < 8 => Try::More,
                _ => NO,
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

    /// Something that is to be found, and not something that is there already: "cats", but not "the comments" or "my orders".
    fn is_new_to_them(&self, from: usize, to: usize, verb: &str) -> bool {
        let (words, only_searches) = (&self.words[from..to], verb == "search");
        let is_there = |word: &Word| has(words::MOMENT, &word.plain) || has(THERE, &word.plain);
        // "Cooking videos", but not "videos".
        let (is_there_first, is_kind) =
            (|word: &Word| is_there(word) || has(KINDS_THERE, &word.plain), words.len() > 1);
        let is_choice = |word: &Word| has(CHOOSES, &word.plain) || word.plain.parse::<u32>().is_ok();
        let (Some(first), Some(last)) = (words.first(), words.last()) else { return false };
        let is_new = !is_there_first(first) && if is_kind { !is_there(last) } else { !is_there_first(last) };
        words::articles(words) == 0 && is_new && (only_searches || !is_choice(first))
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
            searches: site.map(|site| site.shown),
            ..Order::default()
        })
    }

    /// Only where Ctrl or Cmd and F searches the page for certain.
    fn find_on_page(&self, from: usize, to: usize) -> Try {
        // "Find the word refund on this page."
        let called = begins(self.words.get(from..).unwrap_or_default(), CALLED);
        let from = from + called.unwrap_or(0);
        let to = if from < to { Some(to) } else { self.blank(from.min(self.words.len() - 1)) };
        let is_page = |front: &&Front| (front.is_browser && !front.is_new_tab) || front.name == "Preview";
        let front = self.front().filter(is_page).filter(|_| self.app.is_none());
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
        Try::One(Order { steps, doing, done, end: to, is_open: true, ..Order::default() })
    }

    /// What the app in front does with a shortcut that means the same in it for certain.
    fn key(&self, at: usize) -> Try {
        let said = &self.words[at..];
        let meant = |known: &'static Key| {
            let count = begins(said, known.says)?;
            // "Reload. This page is slow."
            let is_one = !said[..count - 1].iter().any(|word| word.ends_sentence);
            Some((count, known, self.fits(known).filter(|_| is_one)?))
        };
        let Some((count, known, app)) = KEYS.iter().filter_map(meant).max_by_key(|(count, ..)| *count) else {
            // "Open" and "go to" are the beginning of nearly everything.
            let is_early = !self.is_over && said.len() > 1;
            let could = |known: &Key| could_be(said, known.says) && self.fits(known).is_some();
            return if is_early && KEYS.iter().any(could) { Try::More } else { NO };
        };
        let (doing, done) = (known.doing.to_string(), known.done.to_string());
        let is_new_tab = known.keys[0].0 == "t" && known.keys[0].1 == [COMMAND] && known.browsers;
        let mut steps: Vec<Value> = known.keys.iter().map(|(name, held)| key(name, held, &app)).collect();
        if is_new_tab && self.app.is_some() {
            steps.insert(0, json!({"type": "open_app", "app": app, "front": true}));
        }
        let leads = if is_new_tab { Leads::NewTab } else { Leads::Nowhere };
        let (end, is_whole) = (at + count, known.is_whole);
        let is_open = known.is_open || is_whole;
        Try::One(Order { steps, doing, done, end, is_open, is_whole, leads, ..Order::default() })
    }

    /// The app in which this shortcut goes, if it is one of those that know it.
    fn fits(&self, known: &Key) -> Option<String> {
        let front = self.front();
        let (name, is_browser) = match &self.app {
            Some(app) => (app.clone(), true),
            None => (front?.name.clone(), front?.is_browser),
        };
        let is_here = known.everywhere || IS_MAC;
        let is_known = known.apps.iter().any(|apps| is_among(apps, &name));
        let is_browser = is_browser && known.browsers && !is_among(known.not_in, &name);
        (is_here && (is_browser || is_known)).then_some(name)
    }

    /// The key for whatever plays. The eye knows the shortest ways to say it.
    fn media(&self, at: usize) -> Try {
        let said = &self.words[at..];
        // In a program for editing "the video" is another one than what plays.
        let is_player = self.front().is_some_and(|front| front.is_browser || is_among(PLAYERS, &front.name));
        let films = if is_player { FILMS } else { &[] };
        let Some(count) = begins(said, PLAYED).max(begins(said, films)).filter(|_| self.app.is_none()) else {
            let could = could_be(said, PLAYED) || could_be(said, films);
            return if could && said.len() > 1 { Try::More } else { NO };
        };
        let steps = vec![json!({"type": "key", "key": "playpause"})];
        let (doing, done) = ("Play or pause".into(), "pressed play or pause".into());
        Try::One(Order { steps, doing, done, end: at + count, is_open: true, ..Order::default() })
    }

    /// Going back to an app that runs, ending one, and those that have an article: "open the calculator". The rest of the apps
    /// the eye knows better.
    fn program(&self, at: usize) -> Try {
        let said = &self.words[at..];
        // A page can have a calculator of its own.
        let is_in_page = self.front().is_none_or(|front| front.is_browser);
        let ways: [(&[&str], &[Names], bool); 3] = [
            (RETURNS, &[BROWSERS, QUITTABLE, OTHERS], true),
            (QUITS, &[QUITTABLE], IS_MAC),
            (STARTS, &[WITH_ARTICLE], !is_in_page),
        ];
        let mut ways = ways.into_iter().filter(|(.., is_here)| *is_here && self.app.is_none());
        let Some((verb, says, names)) =
            ways.clone().find_map(|(says, names, _)| Some((begins(said, says)?, says, names)))
        else {
            return if said.len() > 1 && ways.any(|(says, ..)| could_be(said, says)) { Try::More } else { NO };
        };
        let from = verb + words::articles(&said[verb..]);
        let Some(rest) = said.get(from..).filter(|rest| !rest.is_empty()) else { return Try::More };
        let starts = says == STARTS;
        let is_there = |name: &str| if starts { self.world.is_app(name) } else { self.world.is_running(name) };
        let Some((app, count)) = called(rest, names, is_there) else {
            let could = names.iter().flat_map(|table| table.iter()).any(|(says, _)| could_be(rest, says));
            return if could { Try::More } else { NO };
        };
        let count = count + begins(&rest[count..], &["app|application"]).unwrap_or(0);
        let (step, doing, done) = if says == QUITS {
            (key("q", &[COMMAND], &app), format!("Quitting {app}"), format!("quit {app}"))
        } else {
            opens_app(&app)
        };
        Try::One(Order { steps: vec![step], doing, done, end: at + from + count, is_open: true, ..Order::default() })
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
        let goes = !["open", "show", "launch", "pull", "bring", "load"].contains(&said[0].plain.as_str());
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
        Try::One(Order { steps, doing, done, end, is_open: true, ..Order::default() })
    }

    fn site_named(&self, at: usize) -> Try {
        let Some(verb) = self.verb(at, VISITS) else { return NO };
        self.site_at(verb + words::articles(&self.words[verb..]))
    }

    /// The page whose name begins at this word.
    fn site_at(&self, from: usize) -> Try {
        let Some(rest) = self.words.get(from..).filter(|rest| !rest.is_empty()) else { return Try::More };
        let Some((site, count)) = sites::named(rest) else {
            let could = || sites::SITES.iter().any(|site| could_be(rest, site.names));
            return if !self.is_over && could() { Try::More } else { NO };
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
        Try::One(Order { steps, doing, done, end, is_open: true, leads: Leads::Site(site), ..Order::default() })
    }

    /// "Open YouTube and Gmail": only the name of another page or app, behind a page that was opened.
    pub fn one_more(&self, at: usize) -> Try {
        let from = at + words::articles(&self.words[at..]);
        match self.site_at(from) {
            Try::No(_) if self.app.is_none() => {
                let rest = &self.words[from..];
                let Some((app, count)) = called(rest, &[QUITTABLE, OTHERS], |name| self.world.is_app(name)) else {
                    return NO;
                };
                let (step, doing, done) = opens_app(&app);
                Try::One(Order { steps: vec![step], doing, done, end: from + count, is_open: true, ..Order::default() })
            }
            found => found,
        }
    }

    /// "In Safari", "in a new tab" behind the name of a page. `None` if it is another app.
    fn in_browser(&self, end: &mut usize) -> Option<Option<String>> {
        let rest = &self.words[*end..];
        if let Some(count) = begins(
            rest,
            &["in a|another new? tab", "in|on the|my|a browser", "on the web", "on my|the|this computer|laptop|mac|pc"],
        ) {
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
        let is_theirs = self.words[from - 1].plain == "my";
        if app.is_none()
            && let Some(path) = self.usual(name, of_kind == Some(Kind::Folder), is_theirs)
        {
            return Try::One(self.opened(&path, None, end));
        }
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
        Try::One(self.opened(path, app, end))
    }

    fn opened(&self, path: &Path, app: Option<String>, end: usize) -> Order {
        let shown = path.file_name().unwrap_or_default().to_string_lossy();
        let mut step = json!({"type": "open", "path": path, "front": true});
        if let Some(app) = app {
            step["app"] = app.into();
        }
        let what = if self.world.is_folder(path) { "the folder" } else { "the file" };
        Order {
            steps: vec![step],
            doing: format!("Opening {shown}"),
            done: format!("opened {what} {}", path.display()),
            end,
            is_open: true,
            ..Order::default()
        }
    }

    /// A folder that everybody has, however many others are called so.
    fn usual(&self, name: &[Word], is_folder: bool, is_theirs: bool) -> Option<PathBuf> {
        let home = self.world.home()?;
        let of_name = |says: &[&str]| begins(name, says) == Some(name.len());
        // A page or a mailbox can have a trash of its own.
        if IS_MAC && !is_folder && of_name(TRASH) && self.front().is_some_and(|front| front.name == "Finder") {
            return Some(home.join(".Trash"));
        }
        let own = USUAL.iter().find(|(says, _)| of_name(&[says])).map(|(_, own)| *own)?;
        // "My pictures" can be those in an app.
        if !is_folder && !(is_theirs && ["Downloads", "Documents"].contains(&own)) {
            return None;
        }
        // OneDrive takes some of them away and can leave an empty one behind.
        let places = [home.join(own), home.join("OneDrive").join(own)];
        let mut places = places.into_iter().filter(|path| self.world.is_folder(path));
        let first = places.next()?;
        (IS_MAC || places.next().is_none()).then_some(first)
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
    called(words, &[BROWSERS], |name| world.is_app(name))
}

/// The same for the apps in these tables, if `is_there` knows one of the names that the system has for it.
fn called(words: &[Word], tables: &[Names], is_there: impl Fn(&str) -> bool) -> Option<(String, usize)> {
    let all = tables.iter().flat_map(|table| table.iter());
    let fits = all.filter_map(|(says, called)| Some((begins(words, says)?, called)));
    let (count, called) = fits.max_by_key(|(count, _)| *count)?;
    called.iter().find(|name| is_there(name)).map(|name| (name.to_string(), count))
}

/// Whether this app is one of these. "Adobe Photoshop 2026" is the same one every year.
fn is_among(apps: &[&str], name: &str) -> bool {
    let is_year = |end: &str| end.len() == 4 && end.starts_with("20") && end.bytes().all(|byte| byte.is_ascii_digit());
    let bare = name.rsplit_once(' ').filter(|(_, end)| is_year(end)).map_or(name, |(bare, _)| bare);
    apps.iter().any(|app| app.eq_ignore_ascii_case(bare))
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

/// The step that brings an app to the front, and what the eye and the AI are told.
pub fn opens_app(app: &str) -> (Value, String, String) {
    let step = json!({"type": "open_app", "app": app, "front": true});
    (step, format!("Opening {app}"), format!("opened the app {app}"))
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

#[rustfmt::skip]
const VISITS: &[&str] = &[
    "open", "open up", "go to", "go on", "visit", "launch", "pull up", "bring up", "take me to", "show me", "navigate to", "browse to",
    "go over? to", "go onto", "head over? to", "jump to", "load up?", "fire up",
    "open|make|create|start? a|another? new tab with|for|to|on|at",
];
const SHOWS: &[&str] = &["open", "open up", "go to", "pull up", "bring up", "take me to", "show me", "show"];
#[rustfmt::skip]
const ON_THE_WEB: &[&str] = &[
    "search the web for", "search the internet for", "search the net for", "search web for", "search internet for", "search google for",
    "search online for", "search on google for", "search on the web for", "search on the internet for", "search in google for",
    "do a google search for", "do a web search for", "google search for", "google for",
];
const LOOKS: &[&str] = &["search for", "look up", "search up", "search about"];
/// What they find can also be in the page, in a file or in the head of the AI.
const LOOSE: &[&str] = &["find", "find me", "look for", "search"];
const CALLED: &[&str] = &["the word|words|text|phrase"];
/// What a site has for everybody who is signed in to it, and what somebody has to look for with some thought.
#[rustfmt::skip]
const THERE: &[&str] = &[
    "comment", "comments", "review", "reviews", "reply", "replies", "message", "messages", "notification", "notifications", "history",
    "subscription", "subscriptions", "playlist", "playlists", "order", "orders", "cart", "basket", "wishlist", "follower", "followers",
    "friend", "friends", "profile", "account", "accounts", "inbox", "description", "transcript", "captions", "subtitles", "results",
    "post", "posts", "mail", "mails", "email", "emails", "bug", "bugs", "issue", "issues", "file", "files", "document", "documents",
    "page", "pages", "customers",
    "clients", "leads", "influencers", "creators", "competitors", "people", "users", "companies", "information", "info", "help",
    "ideas", "inspiration", "references", "examples",
];
/// The same alone, but not behind what they are about: "cooking videos".
#[rustfmt::skip]
const KINDS_THERE: &[&str] = &[
    "video", "videos", "clip", "clips", "channel", "channels", "photo", "photos", "picture", "pictures", "image", "images",
];
/// "Find good tutorials": somebody has to choose.
#[rustfmt::skip]
const CHOOSES: &[&str] = &[
    "good", "great", "nice", "best", "better", "cheap", "cheaper", "cheapest", "funny", "interesting", "similar", "popular", "relevant",
    "trending", "viral", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "several", "many", "few", "different",
];
/// What somebody looks for there is mostly their own.
const OF_THEIR_OWN: &[&str] = &["Gmail", "Google Drive", "GitHub"];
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
/// They only end like something that has happened: "google red shoes".
const NO_PAST: &[&str] = &["red", "bed", "led", "speed", "feed", "seed", "weed", "ted", "united", "med"];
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
/// What people call an app, and what the system can call it.
type Names = &'static [(&'static [&'static str], &'static [&'static str])];
#[rustfmt::skip]
const BROWSERS: Names = &[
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
/// Apps that lose nothing when they end, or ask before. Browsers want the key to be held.
#[rustfmt::skip]
const QUITTABLE: Names = &[
    (&["spotify"], &["Spotify"]),
    (&["slack"], &["Slack"]),
    (&["whatsapp", "whats app"], &["WhatsApp"]),
    (&["telegram"], &["Telegram"]),
    (&["discord"], &["Discord"]),
    (&["microsoft? word"], &["Microsoft Word", "Word"]),
    (&["microsoft? excel"], &["Microsoft Excel", "Excel"]),
    (&["microsoft? powerpoint", "microsoft? power point"], &["Microsoft PowerPoint", "PowerPoint"]),
    (&["microsoft? outlook"], &["Microsoft Outlook", "Outlook"]),
    (&["keynote"], &["Keynote"]),
    (&["notion"], &["Notion"]),
    (&["figma"], &["Figma"]),
    (&["obsidian"], &["Obsidian"]),
];
const OTHERS: Names = &[
    (&["finder"], &["Finder"]),
    (&["zoom"], &["zoom.us", "Zoom Workplace", "Zoom"]),
    (&["microsoft teams"], &["Microsoft Teams"]),
    (&["visual studio code", "vs code", "vscode"], &["Visual Studio Code", "Code"]),
];
/// Nothing else is called so in an app or a file.
const WITH_ARTICLE: Names = &[
    (&["calculator"], &["Calculator"]),
    (&["app store"], &["App Store"]),
    (&["activity monitor"], &["Activity Monitor"]),
    (&["system settings|preferences"], &["System Settings", "System Preferences"]),
];
const RETURNS: &[&str] = &["go|switch|jump|take|bring? me? back to", "return to"];
const QUITS: &[&str] = &["quit", "exit"];
const STARTS: &[&str] = &["open|launch|start up? the|my|a", "bring|pull up the|my"];

/// One key plays and pauses, so whoever says these has to know what goes on. "Play some music" and "stop the music", which can
/// come from the radio beside them, do not tell.
const PLAYED: &[&str] = &[
    "pause|unpause|resume the|this|that|my song|track|music|podcast|audiobook|playlist|album",
    "resume|continue playing the? music|song|track|podcast|audiobook|playlist|album",
];
const FILMS: &[&str] = &[
    "pause|unpause|resume the|this|that|my video|film|movie|episode|trailer|clip",
    "resume|continue playing the|this video|film|movie|episode|trailer|clip",
    "unpause it?",
    "pause|resume playback",
    "hit|press play|pause",
];
#[rustfmt::skip]
const PLAYERS: &[&str] = &[
    "Spotify", "Music", "Podcasts", "TV", "QuickTime Player", "VLC", "VLC media player", "IINA", "mpv",
];
const TRASH: &[&str] = &["trash", "trash can"];
/// What people call the folders that everybody has, and how these are called on the disk.
const USUAL: &[(&str, &str)] = &[
    ("download|downloads", "Downloads"),
    ("documents", "Documents"),
    ("desktop", "Desktop"),
    ("pictures", "Pictures"),
    ("music", "Music"),
    ("movies", "Movies"),
    ("videos", "Videos"),
    // A path from the root stays what it is, and only a Mac has this one.
    ("applications", "/Applications"),
];

const IS_MAC: bool = cfg!(target_os = "macos");
const COMMAND: &str = if IS_MAC { "meta" } else { "ctrl" };

/// A key and what is held down with it.
type Press = (&'static str, &'static [&'static str]);

/// Each phrase of the shortcuts that go here, with an app that knows it.
#[cfg(test)]
pub fn phrases() -> impl Iterator<Item = (&'static str, &'static str)> {
    let here = KEYS.iter().filter(|key| key.everywhere || IS_MAC);
    here.flat_map(|key| key.says.iter().map(|says| (*says, if key.browsers { "Helium" } else { key.apps[0][0] })))
}

struct Key {
    says: &'static [&'static str],
    /// Mostly one, else one after the other.
    keys: &'static [Press],
    doing: &'static str,
    done: &'static str,
    /// Where it does this for certain: in browsers but for some, and in these apps.
    browsers: bool,
    not_in: &'static [&'static str],
    apps: &'static [&'static [&'static str]],
    /// Not only on macOS.
    everywhere: bool,
    /// The next words can make something else of it: "skip this part".
    is_open: bool,
    /// Whatever else is said is about it: "a new note about the party".
    is_whole: bool,
}

const KEY: Key = Key {
    says: &[],
    keys: &[],
    doing: "",
    done: "",
    browsers: false,
    not_in: &[],
    apps: &[],
    everywhere: true,
    is_open: false,
    is_whole: false,
};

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
    "PowerPoint", "Visual Studio Code", "Code", "Cursor", "Xcode", "Sublime Text", "Logic Pro", "GarageBand",
];
#[rustfmt::skip]
const PRINTERS: &[&str] = &[
    "TextEdit", "Preview", "Pages", "Numbers", "Keynote", "Microsoft Word", "Microsoft Excel", "Microsoft PowerPoint", "Notes",
    "Calendar", "Mail", "Photos", "Notepad", "Word", "Excel", "PowerPoint",
];
/// One window is one document.
#[rustfmt::skip]
const DOCUMENT_APPS: &[&str] = &[
    "Preview", "TextEdit", "Pages", "Numbers", "Keynote", "Microsoft Word", "Microsoft Excel", "Microsoft PowerPoint",
];
/// Bold, italic and underlined have a shortcut there.
#[rustfmt::skip]
const WRITERS: &[&str] = &[
    "TextEdit", "Notes", "Mail", "Pages", "Numbers", "Keynote", "Microsoft Word", "Microsoft Excel", "Microsoft PowerPoint",
];
const OFFICE: &[&str] = &["Microsoft Word", "Microsoft Excel", "Microsoft PowerPoint", "Word", "Excel", "PowerPoint"];
/// The others take what was undone back with Shift.
#[rustfmt::skip]
const WITH_SHIFT: &[&str] = &[
    "TextEdit", "Notes", "Mail", "Finder", "Pages", "Numbers", "Keynote", "Adobe Photoshop", "Adobe Illustrator", "Adobe After Effects",
    "Adobe Premiere Pro", "DaVinci Resolve", "Visual Studio Code", "Code", "Cursor", "Xcode",
];
const CHATS: &[&str] = &["Slack", "WhatsApp", "Telegram", "Discord", "Messages"];
const MAILERS: &[&str] = &["Mail", "Microsoft Outlook", "Outlook", "Thunderbird"];
const FILERS: &[&str] = &["Finder", "File Explorer", "Files"];
const SLIDES: &[&str] = &["Microsoft PowerPoint", "PowerPoint"];
/// Browsers that keep their private windows under another letter.
const FOXES: &[&str] = &["Firefox", "Zen", "Zen Browser"];

const BACK: Press = if IS_MAC { ("[", &["meta"]) } else { ("left", &["alt"]) };
const HISTORY: Press = if IS_MAC { ("y", &["meta"]) } else { ("h", &["ctrl"]) };
const TODAY: Press = ("t", &[COMMAND]);
const ONWARD: Press = ("right", &[COMMAND]);

#[rustfmt::skip]
const KEYS: &[Key] = &[
    // Browsers.
    Key {
        says: &["open|make|create|start|add|give|get? me? a|another? new|fresh|blank tab", "open up? another tab", "make|create|add another tab", "open up a? new tab"],
        keys: &[("t", &[COMMAND])], doing: "Opening a new tab", done: "opened a new tab", browsers: true, ..KEY
    },
    Key {
        says: &["open|make|create|start|give|get? me? a|another? new|fresh window", "open up? another window", "make|create another window", "open up a? new window"],
        keys: &[("n", &[COMMAND])], doing: "Opening a new window", done: "opened a new window", browsers: true,
        apps: &[&["Finder", "Terminal", "File Explorer"]], ..KEY
    },
    Key {
        says: PRIVATELY, keys: &[("n", &["shift", COMMAND])], doing: "Opening a private window", done: "opened a private window",
        // What comes next would happen in the other window: "and go to example.com".
        browsers: true, not_in: FOXES, is_whole: true, ..KEY
    },
    Key {
        says: PRIVATELY, keys: &[("p", &["shift", COMMAND])], doing: "Opening a private window", done: "opened a private window",
        apps: &[FOXES], is_whole: true, ..KEY
    },
    Key {
        says: &[
            "reload|refresh page?", "reload|refresh the|this|that|my web? page|tab|website|site|browser|webpage", "hit|press refresh|reload",
        ],
        keys: &[("r", &[COMMAND])], doing: "Reloading", done: "reloaded the page", browsers: true, ..KEY
    },
    Key {
        says: &["reload|refresh it|this|that"],
        keys: &[("r", &[COMMAND])], doing: "Reloading", done: "reloaded the page", browsers: true, is_open: true, ..KEY
    },
    Key {
        says: &[
            "reopen|restore the|that|my? last|previous? closed? tab", "open the|that|my? last|previous|recently closed tab again?",
            "reopen|restore|open the|that|my last? tab i|we just? closed again?", "bring|get back the|that|my last? closed? tab",
            "bring|get back the|that|my last? tab i|we just? closed", "bring|get the|that|my last? tab back", "undo close tab",
            "undo closing the|that tab",
        ],
        keys: &[("t", &["shift", COMMAND])], doing: "Opening the closed tab", done: "opened the tab again that was closed last",
        browsers: true, is_open: true, ..KEY
    },
    Key {
        // "The previous page" alone can be one of a list or a book.
        says: &[
            "go|take|bring? me? back to the previous|prior page|site|website", "go? back to the page before", "go? one|1|a page back",
            "go|take? me? back to the page i was on|at before?",
        ],
        keys: &[BACK], doing: "Going back", done: "went back", browsers: true, is_open: true, ..KEY
    },
    Key {
        says: &[
            "bookmark this|the page|site|website|tab", "bookmark this", "add|save this page|site|website? to|in my|the? bookmarks|favorites|favourites",
            "save this page|site|website as a bookmark",
        ],
        // Arc pins the tab.
        keys: &[("d", &[COMMAND])], doing: "Bookmarking", done: "pressed the shortcut for a bookmark", browsers: true, not_in: &["Arc"],
        is_open: true, ..KEY
    },
    Key {
        says: &["open|show me? the|my browser|browsing history"],
        keys: &[HISTORY], doing: "Opening the history", done: "opened the history of the browser", browsers: true,
        not_in: &["Firefox", "Zen", "Zen Browser", "Opera", "Vivaldi"], is_open: true, ..KEY
    },
    Key {
        says: &[
            "zoom in a? little|tiny? bit? more|further|again", "zoom in a little|tiny bit", "zoom in on the|this page|site|website", "zoom the|this page in",
        ],
        keys: &[("=", &[COMMAND])], doing: "Zooming in", done: "zoomed in", browsers: true, is_open: true, ..KEY
    },
    Key {
        says: &["zoom out a? little|tiny? bit? more|further|again", "zoom out a little|tiny bit", "zoom the|this page out"],
        keys: &[("-", &[COMMAND])], doing: "Zooming out", done: "zoomed out", browsers: true, is_open: true, ..KEY
    },
    Key {
        says: &["reset the|this|my? page? zoom level?", "zoom back to normal|100 percent?", "set|put|bring the|my? zoom level? back? to normal|100 percent?", "zoom to 100 percent?"],
        keys: &[("0", &[COMMAND])], doing: "Resetting the zoom", done: "reset the zoom", browsers: true, is_open: true, ..KEY
    },
    // Documents.
    Key {
        says: &[
            "save", "save the|this document|file|project|presentation|spreadsheet|workbook|drawing|sequence|composition",
            "save my document|file|project|work|changes|presentation|spreadsheet", "save the|all changes", "hit|press save",
        ],
        keys: &[("s", &[COMMAND])], doing: "Saving", done: "pressed save", apps: &[SAVERS], ..KEY
    },
    Key {
        says: &[
            "print", "print this", "print page", "print the|this page|document", "print out the|this page|document", "print this out",
            "print the|this page|document out", "open|show me? the print dialog|dialogue|window|menu",
        ],
        keys: &[("p", &[COMMAND])], doing: "Opening the print dialog", done: "opened the print dialog", browsers: true, apps: &[PRINTERS], ..KEY
    },
    Key {
        says: &["paste", "paste here", "paste what|whatever i just? copied here?", "paste from the|my clipboard", "paste the|my clipboard here?", "hit|press paste"],
        keys: &[("v", &[COMMAND])], doing: "Pasting", done: "pasted what was copied", browsers: true, apps: &[KEEPERS, SAVERS, CHATS],
        is_open: true, ..KEY
    },
    // "Redo that" can be about what the AI has done.
    Key {
        says: &["redo", "hit|press redo"],
        keys: &[("z", &["shift", COMMAND])], doing: "Redoing", done: "pressed redo", browsers: true, apps: &[WITH_SHIFT], is_open: true, ..KEY
    },
    Key {
        says: &["redo", "hit|press redo"],
        keys: &[("y", &[COMMAND])], doing: "Redoing", done: "pressed redo", apps: &[OFFICE], is_open: true, ..KEY
    },
    // "Make it bold" can be about the last thing that was spoken of. Elsewhere than on a Mac the letters are others in some languages.
    Key {
        says: &["make this bold", "bold this", "make the|my selection bold", "make the|my selected text|words|word bold"],
        keys: &[("b", &[COMMAND])], doing: "Bold", done: "pressed the shortcut for bold", apps: &[WRITERS], everywhere: false, is_open: true, ..KEY
    },
    Key {
        says: &["make this italic|italics", "put this in italics", "make the|my selection italic", "make the|my selected text|words|word italic"],
        keys: &[("i", &[COMMAND])], doing: "Italic", done: "pressed the shortcut for italic", apps: &[WRITERS], everywhere: false, is_open: true, ..KEY
    },
    Key {
        says: &["underline this", "make this underlined", "underline the|my selection", "underline the|my selected text|words|word"],
        keys: &[("u", &[COMMAND])], doing: "Underlining", done: "pressed the shortcut for underlined", apps: &[WRITERS], everywhere: false,
        is_open: true, ..KEY
    },
    // Something new. What else is said is for its text, and "make me a presentation" asks for all of it.
    Key {
        says: &["open|make|create|start|begin? a|another? new|blank document"],
        keys: &[("n", &[COMMAND])], doing: "Opening a new document", done: "opened a new document",
        apps: &[&["TextEdit", "Pages", "Microsoft Word", "Word", "Adobe Photoshop", "Adobe Illustrator", "Notepad"]], is_whole: true, ..KEY
    },
    Key {
        says: &["open|make|create|start|begin? a|another? new|blank spreadsheet|workbook"],
        keys: &[("n", &[COMMAND])], doing: "Opening a new spreadsheet", done: "opened a new spreadsheet",
        apps: &[&["Numbers", "Microsoft Excel", "Excel"]], is_whole: true, ..KEY
    },
    Key {
        says: &["open|make|create|start|begin? a|another? new|blank presentation"],
        keys: &[("n", &[COMMAND])], doing: "Opening a new presentation", done: "opened a new presentation",
        apps: &[&["Keynote", "Microsoft PowerPoint", "PowerPoint"]], is_whole: true, ..KEY
    },
    Key {
        says: &["open|make|create|start|begin|add|write? a|another? new|blank note"],
        keys: &[("n", &[COMMAND])], doing: "Opening a new note", done: "opened a new note", apps: &[&["Notes"]], everywhere: false,
        is_whole: true, ..KEY
    },
    Key {
        says: &["open|make|create|start|add? a|another? new reminder"],
        keys: &[("n", &[COMMAND])], doing: "Opening a new reminder", done: "opened a new reminder", apps: &[&["Reminders"]], everywhere: false,
        is_whole: true, ..KEY
    },
    Key {
        says: &["open|make|create|start|add? a|another? new event|appointment"],
        keys: &[("n", &[COMMAND])], doing: "Opening a new event", done: "opened a new event", apps: &[&["Calendar"]], everywhere: false,
        is_whole: true, ..KEY
    },
    Key {
        says: &["open|make|create|start|begin|write|compose? a|an|another? new|blank email|mail|message"],
        keys: &[("n", &[COMMAND])], doing: "Opening a new mail", done: "opened a window for a new mail", apps: &[&["Mail"]], everywhere: false,
        is_whole: true, ..KEY
    },
    Key {
        says: &["open|make|create|start|begin|write|compose? a|another? new message|conversation|chat"],
        keys: &[("n", &[COMMAND])], doing: "Opening a new message", done: "opened a new message", apps: &[&["Messages", "Slack"]],
        everywhere: false, is_whole: true, ..KEY
    },
    // Mail. The first two only open a window to write in.
    // "Reply to this mail" can mean that the AI writes the answer.
    Key {
        says: &["reply to? all"],
        keys: &[("r", &["shift", COMMAND])], doing: "Opening a reply to all", done: "opened a window for a reply to all", apps: &[MAILERS],
        is_whole: true, ..KEY
    },
    Key {
        says: &["forward this email|mail|message|one?"],
        keys: &[("f", &["shift", COMMAND])], doing: "Forwarding", done: "opened a window for forwarding the mail", apps: &[&["Mail"]],
        everywhere: false, is_whole: true, ..KEY
    },
    Key {
        says: &["get|fetch|load|download my|the? new mail|mails|email|emails|messages", "refresh|reload|update my|the? inbox|mailbox|mail|mails|email|emails"],
        keys: &[("n", &["shift", COMMAND])], doing: "Getting new mail", done: "had new mail fetched", apps: &[&["Mail"]], everywhere: false,
        is_open: true, ..KEY
    },
    // Files.
    Key {
        says: &["open|make|create|add|give? me? a|another? new folder|directory here?", "make|create|add a|another folder|directory here?"],
        keys: &[("n", &["shift", COMMAND])], doing: "Making a new folder", done: "made a new folder", apps: &[FILERS], is_whole: true, ..KEY
    },
    Key {
        says: &[
            "duplicate this|these", "duplicate this|the|that|my file|folder|document|picture|image|photo|video|item",
            "duplicate these|the files|folders|documents|pictures|images|photos|videos|items", "duplicate the|my selected file|files|folder|folders|items",
            "make|create a copy|duplicate of this|that|the? file|folder|document|picture|image|photo|video",
        ],
        keys: &[("d", &[COMMAND])], doing: "Duplicating", done: "duplicated what is selected", apps: &[&["Finder"]], everywhere: false,
        is_open: true, ..KEY
    },
    Key {
        says: &["get info", "get|show|open me? the? info|information on|about|for|of this|the file|folder|item"],
        keys: &[("i", &[COMMAND])], doing: "Showing the info", done: "opened the info of what is selected", apps: &[&["Finder"]],
        everywhere: false, is_open: true, ..KEY
    },
    Key {
        says: &["go|take? me? up a|one|1 folder|level|directory", "go|take me? to the parent|enclosing folder|directory"],
        keys: &[("up", &["meta"])], doing: "Going up a folder", done: "went up one folder", apps: &[&["Finder"]], everywhere: false, ..KEY
    },
    Key {
        says: &["go|take|bring? me? back to the previous|last folder"],
        keys: &[BACK], doing: "Going back", done: "went back", apps: &[FILERS], ..KEY
    },
    Key {
        says: &["switch|change|go? to? the? list view", "show|view as a? list"],
        keys: &[("2", &["meta"])], doing: "List", done: "switched to the list view", apps: &[&["Finder"]], everywhere: false, ..KEY
    },
    Key {
        says: &["switch|change|go? to? the? icon|icons view", "show|view as icons"],
        keys: &[("1", &["meta"])], doing: "Icons", done: "switched to the icon view", apps: &[&["Finder"]], everywhere: false, ..KEY
    },
    Key {
        says: &["switch|change|go? to? the? column|columns view", "show|view as columns"],
        keys: &[("3", &["meta"])], doing: "Columns", done: "switched to the column view", apps: &[&["Finder"]], everywhere: false, ..KEY
    },
    Key {
        says: &[
            "save and close", "save it and close it", "save the|this|my|all document|file|changes and close it?", "save and close the|this|my document|file|window",
        ],
        keys: &[("s", &[COMMAND]), ("w", &[COMMAND])], doing: "Saving and closing", done: "pressed save and closed the document",
        apps: &[DOCUMENT_APPS], everywhere: false, is_open: true, ..KEY
    },
    // Windows and apps.
    Key {
        says: &["close window", "close this window"],
        keys: &[("w", &[COMMAND])], doing: "Closing the window", done: "closed the window", apps: &[KEEPERS], everywhere: false, ..KEY
    },
    Key {
        says: &["close this|the|my document|file|presentation|spreadsheet|workbook|pdf"],
        keys: &[("w", &[COMMAND])], doing: "Closing the document", done: "closed the document", apps: &[DOCUMENT_APPS], everywhere: false,
        is_open: true, ..KEY
    },
    Key {
        says: &["minimise|minimize this|window?", "minimise|minimize the|this|my window|app"],
        keys: &[("m", &[COMMAND])], doing: "Minimising the window", done: "minimised the window", browsers: true, apps: &[KEEPERS],
        everywhere: false, ..KEY
    },
    // "The browser" can be another app than the one in front.
    Key {
        says: &["minimise|minimize the|this|my browser"],
        keys: &[("m", &[COMMAND])], doing: "Minimising the window", done: "minimised the window", browsers: true, everywhere: false, ..KEY
    },
    Key {
        says: &["hide the|this|my browser"],
        keys: &[("h", &[COMMAND])], doing: "Hiding the app", done: "hid the app", browsers: true, everywhere: false, is_open: true, ..KEY
    },
    Key {
        says: &["make|put the|this|my browser in|into? full screen", "make|put the|this|my browser in|into? fullscreen"],
        keys: &[("f", &["ctrl", "meta"])], doing: "Full screen", done: "switched full screen", browsers: true, everywhere: false, ..KEY
    },
    Key {
        says: &["hide this|the app|application|program"],
        keys: &[("h", &[COMMAND])], doing: "Hiding the app", done: "hid the app", browsers: true, apps: &[KEEPERS], everywhere: false,
        is_open: true, ..KEY
    },
    Key {
        says: &["hide everything else", "hide all? the? other apps|applications|programs"],
        keys: &[("h", &["alt", COMMAND])], doing: "Hiding the other apps", done: "hid the other apps", browsers: true, apps: &[KEEPERS],
        everywhere: false, is_open: true, ..KEY
    },
    Key {
        says: &[
            "full screen mode?", "fullscreen mode?", "go|enter|switch to|into|in? full screen mode?", "go|enter|switch to|into|in? fullscreen mode?",
            "make|put this|it in|into? full screen", "make|put this|it in|into? fullscreen",
        ],
        keys: &[("f", &["ctrl", "meta"])], doing: "Full screen", done: "switched full screen", apps: &[KEEPERS], everywhere: false, ..KEY
    },
    Key {
        says: &[
            "exit|leave|quit|close|end full screen mode?", "exit|leave|quit|close|end fullscreen mode?", "get|go out of full screen mode?",
            "get|go out of fullscreen mode?",
        ],
        keys: &[("f", &["ctrl", "meta"])], doing: "Leaving full screen", done: "switched full screen", apps: &[KEEPERS], everywhere: false, ..KEY
    },
    Key {
        // The film in a page can be meant otherwise.
        says: &["make|put the|this|my window in|into? full screen", "make|put the|this|my window in|into? fullscreen"],
        keys: &[("f", &["ctrl", "meta"])], doing: "Full screen", done: "switched full screen", browsers: true, apps: &[KEEPERS], everywhere: false, ..KEY
    },
    // What a few apps know.
    Key {
        says: &[
            "next song|track", "skip|play the? next song|track", "skip|go to the? next song|track", "skip this|the song|track", "skip this one?",
            "play the next one",
        ],
        keys: &[ONWARD], doing: "Next song", done: "went to the next song", apps: &[&["Spotify"]], is_whole: true, ..KEY
    },
    Key {
        says: &["next channel", "go|move|switch to the? next channel"],
        keys: &[("down", &["alt"])], doing: "Next channel", done: "went to the next channel", apps: &[&["Slack", "Discord"]], is_open: true, ..KEY
    },
    Key {
        says: &["previous channel", "go|move|switch back? to the? previous channel"],
        keys: &[("up", &["alt"])], doing: "Previous channel", done: "went to the previous channel", apps: &[&["Slack", "Discord"]], is_open: true, ..KEY
    },
    Key {
        says: &["next slide", "go|move|skip to the? next slide"],
        keys: &[("pagedown", &[])], doing: "Next slide", done: "went to the next slide", apps: &[SLIDES], is_open: true, ..KEY
    },
    Key {
        says: &["previous slide", "go|move back? to the? previous slide", "go back one|1|a slide", "go? one|1 slide back"],
        keys: &[("pageup", &[])], doing: "Previous slide", done: "went to the previous slide", apps: &[SLIDES], is_open: true, ..KEY
    },
    Key {
        says: &["go|jump|take|bring me? back? to today", "show me? today"],
        keys: &[TODAY], doing: "Today", done: "went to today in the calendar", apps: &[&["Calendar"]], everywhere: false, is_open: true, ..KEY
    },
    Key {
        says: &["switch|change|go to the? day view", "day view"],
        keys: &[("1", &["meta"])], doing: "One day", done: "switched to the day view", apps: &[&["Calendar"]], everywhere: false, ..KEY
    },
    Key {
        says: &["switch|change|go to the? week view", "week view"],
        keys: &[("2", &["meta"])], doing: "One week", done: "switched to the week view", apps: &[&["Calendar"]], everywhere: false, ..KEY
    },
    Key {
        says: &["switch|change|go to the? month view", "month view"],
        keys: &[("3", &["meta"])], doing: "One month", done: "switched to the month view", apps: &[&["Calendar"]], everywhere: false, ..KEY
    },
    Key {
        says: &["show me? tomorrow", "go|jump to tomorrow"],
        keys: &[("1", &["meta"]), TODAY, ONWARD], doing: "Tomorrow", done: "went to tomorrow in the calendar", apps: &[&["Calendar"]],
        everywhere: false, is_open: true, ..KEY
    },
    Key {
        says: &["show me? this week", "go|jump to this week"],
        keys: &[("2", &["meta"]), TODAY], doing: "This week", done: "went to this week in the calendar", apps: &[&["Calendar"]],
        everywhere: false, is_open: true, ..KEY
    },
    Key {
        says: &["show me? next week", "go|jump to next week"],
        keys: &[("2", &["meta"]), TODAY, ONWARD], doing: "Next week", done: "went to next week in the calendar", apps: &[&["Calendar"]],
        everywhere: false, is_open: true, ..KEY
    },
    Key {
        says: &["show me? this month", "go|jump to this month"],
        keys: &[("3", &["meta"]), TODAY], doing: "This month", done: "went to this month in the calendar", apps: &[&["Calendar"]],
        everywhere: false, is_open: true, ..KEY
    },
    Key {
        says: &["show me? next month", "go|jump to next month"],
        keys: &[("3", &["meta"]), TODAY, ONWARD], doing: "Next month", done: "went to next month in the calendar", apps: &[&["Calendar"]],
        everywhere: false, is_open: true, ..KEY
    },
];

const PRIVATELY: &[&str] = &[
    "open|start|launch|create|make|get|give? me? a|an|another? new? private|incognito|inprivate window|tab",
    "open|start|launch incognito|private mode",
    "open|start|go incognito",
    "go|switch to|into incognito mode",
];

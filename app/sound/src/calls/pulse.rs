//! Linux: what the sound server says. PulseAudio speaks this language itself, and PipeWire speaks it too, since nearly every
//! program that listens does it this way. It goes through a socket and needs no library.

use super::{AGAIN, Programs, counts};
use std::collections::HashMap;
use std::io::{Error, ErrorKind, Read, Result, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// What there is in this version, all servers of the last ten years know. A newer one would only make the answers longer.
const VERSION: u32 = 19;
const REPLY: u32 = 2;
const AUTH: u32 = 8;
const SET_CLIENT_NAME: u32 = 9;
const GET_SOURCE_INFO: u32 = 23;
const GET_CLIENT_INFO: u32 = 27;
const GET_SOURCE_OUTPUT_INFO_LIST: u32 = 32;
const SUBSCRIBE: u32 = 35;
const SUBSCRIBE_EVENT: u32 = 66;
/// Whoever records is a "source output".
const SOURCE_OUTPUTS: u32 = 8;
/// There is none.
const NOBODY: u32 = u32::MAX;
/// A server that takes longer than this for an answer hangs.
const ANSWER_TAKES: Duration = Duration::from_secs(5);
const LONGEST_ANSWER: usize = 16 * 1024 * 1024;
const RESTARTS: Duration = Duration::from_secs(1);
/// Before each message there is its length, and four more numbers that matter only for sound.
const HEAD: usize = 20;

pub struct Pulse {
    place: PathBuf,
    server: Option<Server>,
    /// The next try to reach the server.
    again: Instant,
    listens: bool,
}

impl Pulse {
    /// None: the sound server is not on this computer.
    #[cfg(target_os = "linux")]
    pub fn here() -> Option<Pulse> {
        place(|name| std::env::var(name).ok().filter(|value| !value.is_empty())).map(Pulse::at)
    }

    fn at(place: PathBuf) -> Pulse {
        Pulse { place, server: None, again: Instant::now(), listens: false }
    }

    fn look(&mut self, longest: Option<Duration>) -> Result<bool> {
        let server = match &mut self.server {
            Some(server) => server,
            none => none.insert(Server::open(&self.place)?),
        };
        if !server.has_changed && !server.wait(longest)? {
            return Ok(self.listens);
        }
        server.others_listen()
    }
}

impl Programs for Pulse {
    fn wait(&mut self, longest: Option<Duration>) -> bool {
        if self.server.is_none() {
            let rest = self.again.saturating_duration_since(Instant::now());
            std::thread::sleep(longest.map_or(rest, |longest| longest.min(rest)));
            if Instant::now() < self.again {
                return self.listens;
            }
        }
        self.listens = self.look(longest).unwrap_or_else(|_| {
            // There is none, or it has ended, and then it is mostly started again at once. Nobody listens now.
            let soon = if self.server.take().is_some() { RESTARTS } else { AGAIN };
            self.again = Instant::now() + soon;
            false
        });
        self.listens
    }
}

struct Server {
    line: UnixStream,
    /// What has come and is no whole message yet.
    came: Vec<u8>,
    asked: u32,
    /// Somebody has begun or ended to listen since it was asked last.
    has_changed: bool,
}

impl Server {
    fn open(place: &Path) -> Result<Server> {
        let line = UnixStream::connect(place)?;
        line.set_write_timeout(Some(ANSWER_TAKES))?;
        let mut server = Server { line, came: Vec::new(), asked: 0, has_changed: true };
        server.ask(AUTH, |ask| ask.number(VERSION).bytes(&cookie()))?;
        server.ask(SET_CLIENT_NAME, |ask| ask.properties(&[("application.name", "Eyeline")]))?;
        server.ask(SUBSCRIBE, |ask| ask.number(SOURCE_OUTPUTS))?;
        Ok(server)
    }

    /// True when something has changed before this time was over.
    fn wait(&mut self, longest: Option<Duration>) -> Result<bool> {
        let end = longest.map(|longest| Instant::now() + longest);
        while !self.has_changed {
            let Some(message) = self.message(end)? else { return Ok(false) };
            self.notice(&message);
        }
        Ok(true)
    }

    fn notice(&mut self, message: &[u8]) {
        self.has_changed |= Answer(message).number().is_ok_and(|command| command == SUBSCRIBE_EVENT);
    }

    /// The next whole message, or none until `end`.
    fn message(&mut self, end: Option<Instant>) -> Result<Option<Vec<u8>>> {
        loop {
            if let Some(length) = self.came.first_chunk().map(|length| u32::from_be_bytes(*length) as usize) {
                if length > LONGEST_ANSWER {
                    return Err(ErrorKind::InvalidData.into());
                }
                if self.came.len() >= HEAD + length {
                    let rest = self.came.split_off(HEAD + length);
                    let message = std::mem::replace(&mut self.came, rest).split_off(HEAD);
                    return Ok(Some(message));
                }
            }
            let left = end.map(|end| end.saturating_duration_since(Instant::now()));
            if left.is_some_and(|left| left.is_zero()) {
                return Ok(None);
            }
            self.line.set_read_timeout(left)?;
            let mut piece = [0; 4_096];
            match self.line.read(&mut piece) {
                Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
                Ok(count) => self.came.extend_from_slice(&piece[..count]),
                Err(fault) if matches!(fault.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                Err(fault) if fault.kind() == ErrorKind::Interrupted => {}
                Err(fault) => return Err(fault),
            }
        }
    }

    fn ask(&mut self, command: u32, with: impl FnOnce(Question) -> Question) -> Result<Vec<u8>> {
        self.asked += 1;
        let Question(question) = with(Question(Vec::new()).number(command).number(self.asked));
        self.line.write_all(&message(&question))?;
        let end = Some(Instant::now() + ANSWER_TAKES);
        loop {
            let message = self.message(end)?.ok_or(ErrorKind::TimedOut)?;
            let mut answer = Answer(&message);
            match (answer.number()?, answer.number()?) {
                (REPLY, asked) if asked == self.asked => return Ok(answer.0.to_vec()),
                (SUBSCRIBE_EVENT, _) => self.has_changed = true,
                (_, asked) if asked == self.asked => return Err(Error::other("the sound server says no")),
                _ => {}
            }
        }
    }

    /// Whether somebody else listens to a microphone now.
    fn others_listen(&mut self) -> Result<bool> {
        self.has_changed = false;
        let all = self.ask(GET_SOURCE_OUTPUT_INFO_LIST, |ask| ask)?;
        let mut all = Answer(&all);
        while !all.0.is_empty() {
            let one = Recording::read(&mut all)?;
            if one.may_be_call() && counts(one.program(), one.process()) && self.is_heard(&one)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// It is not Eyeline's own, which not every stream says of itself, and it does not record what the loudspeakers play.
    fn is_heard(&mut self, one: &Recording) -> Result<bool> {
        if one.process().is_none() {
            // It may have ended in this moment. Then there is a change to come.
            let Ok(client) = self.ask(GET_CLIENT_INFO, |ask| ask.number(one.client)) else { return Ok(false) };
            let client = Recording { about: Answer(&client).client()?, ..Recording::default() };
            if !counts(client.program(), client.process()) {
                return Ok(false);
            }
        }
        if one.source == NOBODY {
            return Ok(true);
        }
        let Ok(source) = self.ask(GET_SOURCE_INFO, |ask| ask.number(one.source).nothing()) else { return Ok(true) };
        Ok(Answer(&source).monitored_sink()? == NOBODY)
    }
}

/// Where the server listens, as all programs find it.
#[cfg(any(target_os = "linux", test))]
fn place(set: impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    if let Some(server) = set("PULSE_SERVER") {
        // One on another computer hears another microphone.
        let (_, place) = server.split_once("unix:")?;
        return place.split(' ').next().map(PathBuf::from);
    }
    let folder = set("PULSE_RUNTIME_PATH").or_else(|| Some(set("XDG_RUNTIME_DIR")? + "/pulse"))?;
    Some(Path::new(&folder).join("native"))
}

fn message(content: &[u8]) -> Vec<u8> {
    let length = (content.len() as u32).to_be_bytes();
    [&length[..], &u32::MAX.to_be_bytes(), &[0; HEAD - 8], content].concat()
}

/// Servers on this computer know who asks. Some that are set up in another way want to see this file.
fn cookie() -> Vec<u8> {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let config = std::env::var_os("XDG_CONFIG_HOME").map_or_else(|| home.join(".config"), PathBuf::from);
    let mut cookie = std::fs::read(config.join("pulse/cookie")).unwrap_or_default();
    cookie.resize(256, 0);
    cookie
}

/// A program that records, or a part of one.
#[derive(Debug, Default, PartialEq)]
struct Recording {
    client: u32,
    source: u32,
    /// Its sound is changed for it in this way.
    method: String,
    about: HashMap<String, String>,
    is_paused: bool,
}

impl Recording {
    fn read(from: &mut Answer) -> Result<Recording> {
        let (_index, _name, _module) = (from.number()?, from.text()?, from.number()?);
        let (client, source) = (from.number()?, from.number()?);
        // How it sounds, and how late it is.
        (0..4).try_for_each(|_| from.skip())?;
        let (method, _driver) = (from.text()?, from.text()?);
        Ok(Recording { client, source, method, about: from.properties()?, is_paused: from.is_true()? })
    }

    fn about(&self, what: &str) -> &str {
        self.about.get(what).map_or("", String::as_str)
    }

    fn process(&self) -> Option<u32> {
        self.about("application.process.id").parse().ok()
    }

    fn program(&self) -> &str {
        self.about("application.process.binary")
    }

    /// The little bars that show how loud a microphone is are no call, nor are the parts of the sound server itself, such as one
    /// that takes the noise out of a microphone for everybody.
    fn may_be_call(&self) -> bool {
        let is_meter =
            self.method == "peaks" || ["stream.monitor", "resample.peaks"].iter().any(|it| self.about(it) == "true");
        let hears_loudspeakers = self.about("stream.capture.sink") == "true";
        let is_of_server = self.client == NOBODY || self.about.contains_key("node.link-group");
        !self.is_paused && !is_meter && !hears_loudspeakers && !is_of_server
    }
}

/// Every value has a letter before it that says what it is.
struct Question(Vec<u8>);

impl Question {
    fn number(mut self, number: u32) -> Self {
        self.0.push(b'L');
        self.0.extend_from_slice(&number.to_be_bytes());
        self
    }

    fn bytes(mut self, bytes: &[u8]) -> Self {
        self.0.push(b'x');
        self.0.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
        self.0.extend_from_slice(bytes);
        self
    }

    fn text(mut self, text: &str) -> Self {
        self.0.push(b't');
        self.0.extend_from_slice(text.as_bytes());
        self.0.push(0);
        self
    }

    fn nothing(mut self) -> Self {
        self.0.push(b'N');
        self
    }

    fn properties(mut self, all: &[(&str, &str)]) -> Self {
        self.0.push(b'P');
        for (name, value) in all {
            let value = [value.as_bytes(), &[0]].concat();
            self = self.text(name).number(value.len() as u32).bytes(&value);
        }
        self.nothing()
    }
}

/// What has not been read of an answer yet.
struct Answer<'a>(&'a [u8]);

impl<'a> Answer<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(count).ok_or(ErrorKind::InvalidData)?;
        self.0 = rest;
        Ok(taken)
    }

    fn kind(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    fn expect(&mut self, kind: u8) -> Result<()> {
        if self.kind()? == kind { Ok(()) } else { Err(ErrorKind::InvalidData.into()) }
    }

    fn whole(&mut self) -> Result<u32> {
        self.take(4).map(|bytes| u32::from_be_bytes(bytes.try_into().expect("four of them")))
    }

    fn number(&mut self) -> Result<u32> {
        self.expect(b'L')?;
        self.whole()
    }

    fn is_true(&mut self) -> Result<bool> {
        Ok(self.kind()? == b'1')
    }

    /// Empty also when there is none.
    fn text(&mut self) -> Result<String> {
        match self.kind()? {
            b'N' => Ok(String::new()),
            b't' => {
                let length = self.0.iter().position(|byte| *byte == 0).ok_or(ErrorKind::InvalidData)?;
                let text = String::from_utf8_lossy(self.take(length)?).into_owned();
                self.take(1)?;
                Ok(text)
            }
            _ => Err(ErrorKind::InvalidData.into()),
        }
    }

    fn properties(&mut self) -> Result<HashMap<String, String>> {
        self.expect(b'P')?;
        let mut all = HashMap::new();
        while self.0.first() == Some(&b't') {
            let name = self.text()?;
            let length = self.number()?;
            self.expect(b'x')?;
            self.whole()?;
            let value = String::from_utf8_lossy(self.take(length as usize)?);
            all.insert(name, value.trim_end_matches('\0').to_owned());
        }
        self.expect(b'N')?;
        Ok(all)
    }

    /// A value that says nothing here.
    fn skip(&mut self) -> Result<()> {
        let length = match self.kind()? {
            b'0' | b'1' | b'N' => 0,
            b'B' => 1,
            b'L' | b'V' => 4,
            // What the samples are like.
            b'a' => 6,
            b'U' | b'R' | b'r' | b'T' => 8,
            // Which channels there are, and how loud each of them is.
            b'm' => usize::from(self.kind()?),
            b'v' => 4 * usize::from(self.kind()?),
            _ => return Err(ErrorKind::InvalidData.into()),
        };
        self.take(length).map(drop)
    }

    /// Of an answer about a program.
    fn client(&mut self) -> Result<HashMap<String, String>> {
        let (_index, _name, _module, _driver) = (self.number()?, self.text()?, self.number()?, self.text()?);
        self.properties()
    }

    /// Of an answer about a microphone: the loudspeakers whose sound it gives, or `NOBODY` when it is a real one.
    fn monitored_sink(&mut self) -> Result<u32> {
        let (_index, _name, _description) = (self.number()?, self.text()?, self.text()?);
        // Its sound, its module and how loud it is.
        (0..5).try_for_each(|_| self.skip())?;
        self.number()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;
    use std::sync::{Arc, Mutex};

    const MICROPHONE: u32 = 1;
    const LOUDSPEAKERS: u32 = 2;

    /// Discord with a real microphone, but for this.
    fn recording(change: impl FnOnce(&mut Recording)) -> Recording {
        let about = [("application.process.id", "1"), ("application.process.binary", "Discord")];
        let about = about.map(|(name, value)| (name.to_owned(), value.to_owned())).into();
        let mut one = Recording { client: 5, source: MICROPHONE, about, ..Recording::default() };
        change(&mut one);
        one
    }

    fn says(name: &str, value: &str) -> Recording {
        recording(|one| drop(one.about.insert(name.into(), value.into())))
    }

    impl Question {
        fn raw(mut self, bytes: &[u8]) -> Self {
            self.0.extend_from_slice(bytes);
            self
        }

        fn about(self, about: &HashMap<String, String>) -> Self {
            self.properties(&about.iter().map(|(name, value)| (name.as_str(), value.as_str())).collect::<Vec<_>>())
        }
    }

    /// Two channels: what they are, and how loud.
    const SOUND: &[u8] = b"a\x03\x02\x00\x00\xbb\x80m\x02\x01\x02";
    const LOUD: &[u8] = b"v\x02\x00\x01\x00\x00\x00\x01\x00\x00";
    const TIME: &[u8] = b"U\x00\x00\x00\x00\x00\x00\x00\x07";

    /// A sound server with these programs that record.
    struct Server {
        place: PathBuf,
        all: Arc<Mutex<Vec<Recording>>>,
        lines: Arc<Mutex<Vec<UnixStream>>>,
    }

    impl Server {
        fn new(name: &str) -> Server {
            let place = std::env::temp_dir().join(format!("eyeline-{name}-{}", std::process::id()));
            drop(std::fs::remove_file(&place));
            let listener = UnixListener::bind(&place).unwrap();
            let (all, lines) = (Arc::new(Mutex::new(Vec::new())), Arc::new(Mutex::new(Vec::new())));
            let (its, open) = (Arc::clone(&all), Arc::clone(&lines));
            std::thread::spawn(move || {
                for line in listener.incoming().map_while(Result::ok) {
                    open.lock().unwrap().push(line.try_clone().unwrap());
                    let its = Arc::clone(&its);
                    std::thread::spawn(move || drop(Server::serve(line, &its)));
                }
            });
            Server { place, all, lines }
        }

        fn serve(mut line: UnixStream, all: &Mutex<Vec<Recording>>) -> Result<()> {
            loop {
                let mut head = [0; HEAD];
                line.read_exact(&mut head)?;
                let mut asked = vec![0; u32::from_be_bytes(head[..4].try_into().unwrap()) as usize];
                line.read_exact(&mut asked)?;
                let mut asked = Answer(&asked);
                let (command, number) = (asked.number()?, asked.number()?);
                let reply = Question(Vec::new()).number(REPLY).number(number);
                let reply = match command {
                    AUTH => {
                        assert_eq!(asked.number()?, VERSION);
                        reply.number(VERSION)
                    }
                    SET_CLIENT_NAME => reply.number(9),
                    SUBSCRIBE => {
                        assert_eq!(asked.number()?, SOURCE_OUTPUTS);
                        reply
                    }
                    GET_SOURCE_OUTPUT_INFO_LIST => all.lock().unwrap().iter().fold(reply, |reply, one| {
                        let reply = reply.number(3).text("a call").number(NOBODY).number(one.client).number(one.source);
                        let reply = reply.raw(SOUND).raw(TIME).raw(TIME).text(&one.method).text("a driver");
                        reply.about(&one.about).raw(if one.is_paused { b"1" } else { b"0" })
                    }),
                    // The client 7 is this program itself.
                    GET_CLIENT_INFO => {
                        let id = if asked.number()? == 7 { std::process::id() } else { 1 };
                        let reply = reply.number(7).text("somebody").number(NOBODY).nothing();
                        reply.properties(&[("application.process.id", &id.to_string())])
                    }
                    GET_SOURCE_INFO => {
                        let sink = if asked.number()? == LOUDSPEAKERS { 4 } else { NOBODY };
                        let reply = reply.number(1).text("source").text("A source").raw(SOUND).number(NOBODY);
                        reply.raw(LOUD).raw(b"0").number(sink).nothing()
                    }
                    other => panic!("nobody asks for {other}"),
                };
                // In two pieces, with something else before it.
                let sent = [Server::event(), message(&reply.0)].concat();
                let (first, second) = sent.split_at(sent.len() - 9);
                line.write_all(first)?;
                std::thread::sleep(Duration::from_millis(2));
                line.write_all(second)?;
            }
        }

        fn event() -> Vec<u8> {
            message(&Question(Vec::new()).number(SUBSCRIBE_EVENT).number(NOBODY).number(1).number(3).0)
        }

        fn has(&self, all: Vec<Recording>) {
            *self.all.lock().unwrap() = all;
            self.lines.lock().unwrap().iter_mut().for_each(|line| drop(line.write_all(&Server::event())));
        }

        /// All who are connected lose their connection.
        fn end(&self) {
            let lines = std::mem::take(&mut *self.lines.lock().unwrap());
            lines.iter().for_each(|line| drop(line.shutdown(std::net::Shutdown::Both)));
        }
    }

    impl Drop for Server {
        fn drop(&mut self) {
            drop(std::fs::remove_file(&self.place));
        }
    }

    /// Nothing more comes of its own accord after this.
    const SOON: Option<Duration> = Some(Duration::from_millis(60));

    fn after_changes(pulse: &mut Pulse) -> bool {
        (0..12).map(|_| pulse.wait(SOON)).last().unwrap()
    }

    #[test]
    fn hears_when_a_program_begins_and_ends_to_listen() {
        let server = Server::new("call");
        let mut pulse = Pulse::at(server.place.clone());
        assert!(!after_changes(&mut pulse), "nobody listens");
        server.has(vec![recording(|_| ())]);
        assert!(after_changes(&mut pulse));
        // Another one is there already, and goes on.
        server.has(vec![says("application.process.binary", "eyeline-eye"), recording(|_| ())]);
        assert!(after_changes(&mut pulse));
        server.has(Vec::new());
        assert!(!after_changes(&mut pulse));
    }

    /// The news came together with an answer that did not know of it yet.
    #[test]
    fn a_change_in_the_middle_of_a_question_is_not_lost() {
        let server = Server::new("middle");
        let mut pulse = Pulse::at(server.place.clone());
        assert!(!pulse.wait(SOON));
        *server.all.lock().unwrap() = vec![recording(|_| ())];
        assert!(pulse.wait(SOON));
    }

    #[test]
    fn not_everything_that_records_is_a_call() {
        let server = Server::new("others");
        let mut pulse = Pulse::at(server.place.clone());
        let own = std::process::id().to_string();
        for (what, one, is_call) in [
            ("Discord", recording(|_| ()), true),
            ("a program that does not say who it is", recording(|one| one.about.clear()), true),
            ("a microphone that is just being connected", recording(|one| one.source = NOBODY), true),
            ("Eyeline", says("application.process.id", &own), false),
            (
                "Eyeline, when only its client says so",
                recording(|one| (one.client, one.about) = (7, HashMap::new())),
                false,
            ),
            ("it has the microphone but does not listen", recording(|one| one.is_paused = true), false),
            ("the sound of the loudspeakers", recording(|one| one.source = LOUDSPEAKERS), false),
            ("the same in PipeWire", says("stream.capture.sink", "true"), false),
            ("the bar in the settings", recording(|one| one.method = "peaks".into()), false),
            ("the same in PipeWire", says("stream.monitor", "true"), false),
            ("a part of the sound server", recording(|one| one.client = NOBODY), false),
            ("the same in PipeWire", says("node.link-group", "echo-cancel-1"), false),
        ] {
            server.has(vec![one]);
            assert_eq!(after_changes(&mut pulse), is_call, "{what}");
        }
    }

    #[test]
    fn finds_the_server_of_this_computer() {
        let find = |set: &[(&str, &str)]| {
            place(|name| set.iter().find(|(it, _)| *it == name).map(|(_, value)| (*value).to_owned()))
        };
        let usual = ("XDG_RUNTIME_DIR", "/run/user/1000");
        assert_eq!(find(&[usual]), Some("/run/user/1000/pulse/native".into()));
        assert_eq!(find(&[usual, ("PULSE_RUNTIME_PATH", "/run/p")]), Some("/run/p/native".into()));
        assert_eq!(find(&[usual, ("PULSE_SERVER", "{4f}unix:/tmp/p/native tcp:a:1")]), Some("/tmp/p/native".into()));
        assert!(find(&[usual, ("PULSE_SERVER", "tcp:studio:4713")]).is_none() && find(&[]).is_none());
    }

    #[test]
    fn a_server_that_starts_again_is_asked_again() {
        let server = Server::new("again");
        let mut pulse = Pulse::at(server.place.clone());
        server.has(vec![recording(|_| ())]);
        assert!(after_changes(&mut pulse));
        server.end();
        assert!(!pulse.wait(None), "it is gone, and so are all who listened");
        assert!((0..40).any(|_| pulse.wait(SOON)), "and there again");
    }

    #[test]
    fn without_a_server_nobody_listens_and_it_costs_nothing() {
        let mut pulse = Pulse::at(std::env::temp_dir().join("eyeline-no-server"));
        assert!(!pulse.wait(SOON));
        let start = Instant::now();
        assert!(!pulse.wait(SOON) && start.elapsed() >= SOON.unwrap());
        assert!(pulse.again > start + AGAIN / 2);
    }

    #[test]
    fn an_answer_that_is_wrong_ends_nothing_but_the_question() {
        for wrong in [&b""[..], b"L\0\0", b"x", b"L\0\0\0\x01t\xffno end", b"P\0"] {
            assert!(Recording::read(&mut Answer(wrong)).is_err());
            assert!(Answer(wrong).monitored_sink().is_err() && Answer(wrong).client().is_err());
        }
    }
}

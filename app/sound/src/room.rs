use crate::devices::{Devices, Waiting};
use crate::echo::Echo;
use crate::listener::{Answer, Listener, Which};
use crate::slicer::{RATE, Resampler, Slicer};
use crate::speed;
use eyeline_voice::orders::Orders;
use parts::{Heard, Tell};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// Everything that can happen to the room.
pub enum Event {
    Open,
    Close,
    /// Names that may be said to the ears.
    Know(Vec<String>),
    /// Whether this sentence was for Eyeline.
    Learn(String, bool),
    Say(String),
    Hush,
    /// Silence in the middle of the word, until it goes on or is hushed.
    Pause,
    Resume,
    /// Nobody needs the room any more.
    End,
    /// The microphone with this number heard this, one channel.
    Captured(u64, Vec<f32>),
    /// The loudspeakers with this number got this, one channel.
    Played(u64, Vec<f32>),
    /// The device with this number is gone, or is not the chosen one any more.
    Lost(u64),
    /// The next sound of an order, or none when the order is done.
    Made(u32, Vec<f32>),
    /// How much whoever that is sounds like the owner.
    Looked(Which, Option<f32>),
    /// The first sentences have shown whose Eyeline it is.
    KnowsOwner,
    /// This computer needs so many seconds to read a sentence of four seconds.
    Speed(f64),
    /// The person's own switch: everybody is heard, or only the voice that is known.
    HearAnybody(bool),
    /// The voice has broken down. It begins again with the next order.
    Mute,
    Read(Answer),
    /// Speech can be read, or not.
    Ready(bool),
}

/// Why a device cannot be opened.
#[derive(Debug, PartialEq)]
pub enum Trouble {
    Missing,
    Forbidden,
    Broken,
}

impl From<cpal::Error> for Trouble {
    fn from(fault: cpal::Error) -> Self {
        match fault.kind() {
            cpal::ErrorKind::DeviceNotAvailable => Self::Missing,
            cpal::ErrorKind::PermissionDenied => Self::Forbidden,
            _ => Self::Broken,
        }
    }
}

impl Trouble {
    /// For the person to read, when it is the microphone.
    fn reason(&self) -> &'static str {
        match self {
            Self::Missing => "No microphone was found. Plug one in, then switch the microphone on again.",
            Self::Forbidden if cfg!(windows) => {
                "Eyeline may not use the microphone. Open Settings > Privacy & security > Microphone, let desktop apps use it, \
                 then switch the microphone on again."
            }
            Self::Forbidden => {
                "Eyeline may not use the microphone. Allow it in the settings of this computer, then switch the microphone on \
                 again."
            }
            Self::Broken => "The microphone could not be started. Unplug it, plug it in again and try once more.",
        }
    }
}

const LOST: &str = "The microphone stopped working. Check that it is plugged in, then switch it on again.";
const TOO_SLOW: &str = "This computer is too slow for Eyeline to listen. You can still type to it: click the eye with the right \
                        mouse button and choose \"Type instead\".";
const DEAF: &str = "Speech recognition could not be started. Install Eyeline again, then switch the microphone on.";

/// A new device needs a moment before it works.
const SOON: Duration = Duration::from_millis(300);
const LATER: Duration = Duration::from_secs(1);
/// A microphone that gives nothing for so long has stopped without a word, for example after sleep.
const DEAD: Duration = Duration::from_secs(3);
/// Loudspeakers run on for so long after the last sound, because more may come. In a conversation it is longer: each time they
/// begin again, the echo has to be found again.
const LINGER: Duration = Duration::from_secs(3);
const LINGER_IN_TALK: Duration = Duration::from_secs(20);
/// The voice can need a second for the first sentence of all. After so long something is wrong.
const PATIENCE: Duration = Duration::from_secs(15);
/// So often a device or the voice may fail before it is given up.
const TRIES: usize = 7;
const VOICE_TRIES: usize = 3;

/// The ears, the voice and what they share: the devices, and the air between the loudspeakers and the microphone. One thread owns it. It gets
/// events, and `look` does what time brings.
pub struct Room<D: Devices> {
    devices: D,
    listener: Listener,
    heard: Tell<Heard>,
    is_open: bool,
    /// This computer cannot read as quickly as people speak.
    is_too_slow: bool,
    microphone: Option<Microphone>,
    last_sound: Instant,

    orders: Arc<Orders>,
    silence: Tell<()>,
    /// Sentences on their way to the room.
    coming: Arc<Mutex<usize>>,
    /// Those whose sound is not complete, with their numbers.
    sentences: VecDeque<(u32, String)>,
    /// The number of the last sentence, and of the last one that was forgotten.
    last: u32,
    forgotten: u32,
    /// Sound that is still to be heard.
    waiting: Waiting,
    /// The voice is silent in the middle of a word, and this is still to be heard when it goes on. The loudspeakers run on
    /// with silence, so that what is known about their echo stays right.
    held: Option<VecDeque<f32>>,
    /// There was something to say, and nobody has been told that all of it has been said.
    is_talking: bool,
    loudspeakers: Option<Loudspeakers>,
    /// When something was last heard from the voice, or it was given something to do.
    last_sign: Instant,
    voice_failures: usize,

    echo: Option<Echo>,
    number: u64,
    /// How often the microphone and the loudspeakers have failed since they last worked.
    deaf: usize,
    dumb: usize,
    /// When the devices are opened again.
    again: Option<Instant>,
}

struct Microphone {
    number: u64,
    resampler: Resampler,
    slicer: Slicer,
}

struct Loudspeakers {
    number: u64,
    /// For the ears, which have to know what is played.
    resampler: Resampler,
    last_sound: Instant,
}

impl<D: Devices> Room<D> {
    pub fn new(
        devices: D,
        listener: Listener,
        heard: Tell<Heard>,
        orders: Arc<Orders>,
        silence: Tell<()>,
        coming: Arc<Mutex<usize>>,
        now: Instant,
    ) -> Self {
        Self {
            devices,
            listener,
            heard,
            is_open: false,
            is_too_slow: false,
            microphone: None,
            last_sound: now,
            orders,
            silence,
            coming,
            sentences: VecDeque::new(),
            last: 0,
            forgotten: 0,
            waiting: Waiting::default(),
            held: None,
            is_talking: false,
            loudspeakers: None,
            last_sign: now,
            voice_failures: 0,
            echo: None,
            number: 0,
            deaf: 0,
            dumb: 0,
            again: None,
        }
    }

    pub fn take(&mut self, event: Event, now: Instant) {
        match event {
            Event::Open => self.open(now),
            Event::Close => self.close(),
            Event::Know(names) => self.listener.know(names),
            Event::Learn(sentence, was_for_eyeline) => self.listener.learn(&sentence, was_for_eyeline),
            Event::Say(text) => self.say(text, now),
            Event::Hush => self.hush(),
            Event::Pause => self.pause(),
            Event::Resume => self.resume(),
            Event::End => {
                self.hush();
                self.close();
                self.devices.close_loudspeakers();
                self.orders.close();
            }
            Event::Captured(number, samples) => self.capture(number, &samples, now),
            Event::Played(number, samples) => self.played(number, &samples, now),
            Event::Lost(number) => self.lose(number, now),
            Event::Made(number, samples) if number > self.forgotten => self.make(number, &samples, now),
            Event::Made(..) => {}
            Event::Mute => self.mute(now),
            Event::Read(answer) => {
                if let (true, Err(reason)) = (self.is_open, self.listener.take(answer)) {
                    self.fail(reason);
                }
            }
            // Also when the ears are closed: then it only knows that no look is on its way any more.
            Event::Looked(which, likeness) => self.listener.see(which, likeness),
            Event::KnowsOwner => {
                self.listener.has_found_owner();
                (self.heard)(Heard::KnowsOwner);
            }
            Event::Speed(seconds) => {
                self.listener.be_patient(seconds > speed::SLOW);
                self.is_too_slow = seconds > speed::TOO_SLOW;
                if self.is_too_slow {
                    self.fail(TOO_SLOW);
                }
            }
            Event::HearAnybody(anybody) => self.listener.hear_anybody(anybody),
            Event::Ready(true) => {}
            Event::Ready(false) => self.fail(DEAF),
        }
    }

    /// When `look` has something to do.
    pub fn deadline(&self) -> Option<Instant> {
        let dead = self.microphone.as_ref().map(|_| self.last_sound + DEAD);
        let linger = self.loudspeakers.as_ref().filter(|_| self.is_quiet()).map(|it| it.last_sound + self.linger());
        let patience = (!self.sentences.is_empty()).then_some(self.last_sign + PATIENCE);
        [self.again, dead, linger, patience].into_iter().flatten().min()
    }

    pub fn look(&mut self, now: Instant) {
        if self.deadline().is_none_or(|at| at > now) {
            return;
        }
        if !self.sentences.is_empty() && self.last_sign + PATIENCE <= now {
            self.voice_failures = VOICE_TRIES;
            self.mute(now);
        }
        if self.is_quiet() && self.loudspeakers.as_ref().is_some_and(|it| it.last_sound + self.linger() <= now) {
            self.stop_loudspeakers();
        }
        let is_dead = self.microphone.is_some() && self.last_sound + DEAD <= now;
        if self.again.is_some_and(|at| at <= now) || is_dead {
            self.restart(now);
        }
    }

    // The ears.

    fn open(&mut self, now: Instant) {
        if self.is_open {
            return;
        }
        self.is_open = true;
        if self.is_too_slow {
            return self.fail(TOO_SLOW);
        }
        self.deaf = 0;
        self.listener.get_ready();
        if let Err(trouble) = self.start_microphone(now) {
            self.fail(trouble.reason());
        }
    }

    fn close(&mut self) {
        self.is_open = false;
        self.microphone = None;
        self.devices.close_microphone();
        self.listener.stop();
        self.echo = None;
    }

    fn fail(&mut self, reason: &str) {
        if self.is_open {
            self.close();
            (self.heard)(Heard::Failed(reason.to_owned()));
        }
    }

    fn start_microphone(&mut self, now: Instant) -> Result<(), Trouble> {
        self.number += 1;
        let rate = self.devices.open_microphone(self.number)?;
        self.microphone =
            Some(Microphone { number: self.number, resampler: Resampler::new(rate, RATE), slicer: Slicer::default() });
        self.last_sound = now;
        Ok(())
    }

    fn capture(&mut self, number: u64, samples: &[f32], now: Instant) {
        let Some(microphone) = self.microphone.as_mut().filter(|it| it.number == number && !samples.is_empty()) else {
            return;
        };
        (self.last_sound, self.deaf) = (now, 0);
        for piece in microphone.slicer.cut(&microphone.resampler.feed(samples)) {
            let heard = match self.echo.as_mut().filter(|_| self.loudspeakers.is_some()) {
                Some(echo) => {
                    let clean = echo.clean(&piece);
                    self.listener.hear_beside(clean, echo.since_sound())
                }
                None => self.listener.hear_beside(piece, f64::INFINITY),
            };
            if let Err(reason) = heard {
                return self.fail(reason);
            }
        }
    }

    // The voice.

    fn say(&mut self, text: String, now: Instant) {
        {
            let mut coming = lock(&self.coming);
            *coming = coming.saturating_sub(1);
        }
        self.listener.expect(&text, !self.is_talking);
        self.is_talking = true;
        self.last += 1;
        if self.voice_failures < VOICE_TRIES {
            self.order(self.last, &text);
            if self.sentences.is_empty() {
                self.last_sign = now;
            }
            self.sentences.push_back((self.last, text));
            // They need a moment, and the first word is soon there.
            self.start_loudspeakers(now);
        }
        self.rest();
    }

    fn order(&self, number: u32, text: &str) {
        let line: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
        self.orders.add(&format!("say {number} {line}"));
    }

    fn hush(&mut self) {
        self.orders.add("hush");
        self.forgotten = self.last;
        self.sentences.clear();
        lock(&self.waiting).clear();
        self.held = None;
        self.is_talking = false;
    }

    fn pause(&mut self) {
        // When all has been said, nobody will let it go on, and the next sentence would never be heard.
        if self.is_talking && self.held.is_none() {
            self.held = Some(std::mem::take(&mut *lock(&self.waiting)));
        }
    }

    fn resume(&mut self) {
        if let Some(held) = self.held.take() {
            lock(&self.waiting).extend(held);
        }
    }

    fn make(&mut self, number: u32, samples: &[f32], now: Instant) {
        self.last_sign = now;
        if samples.is_empty() {
            self.sentences.retain(|(waiting, _)| *waiting != number);
            self.voice_failures = 0;
            return self.rest();
        }
        match &mut self.held {
            Some(held) => held.extend(samples),
            None => lock(&self.waiting).extend(samples),
        }
        self.start_loudspeakers(now);
    }

    /// What it has not finished is said once more, or never, when it fails again and again.
    fn mute(&mut self, now: Instant) {
        self.voice_failures += 1;
        self.last_sign = now;
        if self.voice_failures >= VOICE_TRIES {
            self.sentences.clear();
            self.forgotten = self.last;
        }
        self.orders.add("hush");
        for (number, _) in &mut self.sentences {
            self.last += 1;
            // Sound of the first attempt that is still on its way is not heard twice.
            self.forgotten = self.forgotten.max(*number);
            *number = self.last;
        }
        self.sentences.iter().for_each(|(number, text)| self.order(*number, text));
        self.rest();
    }

    fn start_loudspeakers(&mut self, now: Instant) {
        if self.loudspeakers.is_some() || self.again.is_some() {
            return;
        }
        self.number += 1;
        match self.devices.open_loudspeakers(self.number, Arc::clone(&self.waiting)) {
            Ok(rate) => {
                let resampler = Resampler::new(rate, RATE);
                self.loudspeakers = Some(Loudspeakers { number: self.number, resampler, last_sound: now });
                if self.is_open {
                    self.echo.get_or_insert_default();
                }
            }
            Err(_) => self.again = Some(now + LATER),
        }
    }

    fn stop_loudspeakers(&mut self) {
        self.loudspeakers = None;
        self.devices.close_loudspeakers();
        if let Some(echo) = &mut self.echo {
            echo.pause();
        }
    }

    fn played(&mut self, number: u64, samples: &[f32], now: Instant) {
        let Some(loudspeakers) = self.loudspeakers.as_mut().filter(|it| it.number == number) else { return };
        if samples.iter().any(|sample| *sample != 0.0) {
            loudspeakers.last_sound = now;
            self.dumb = 0;
        }
        if self.is_open {
            let echo = self.echo.get_or_insert_default();
            echo.play(&loudspeakers.resampler.feed(samples));
        }
        self.rest();
    }

    fn linger(&self) -> Duration {
        if self.is_open { LINGER_IN_TALK } else { LINGER }
    }

    /// Nothing is said or made now.
    fn is_quiet(&self) -> bool {
        let is_held = self.held.as_ref().is_some_and(|held| !held.is_empty());
        self.sentences.is_empty() && !is_held && lock(&self.waiting).is_empty()
    }

    /// Tells when all has been said, unless there is more on its way.
    fn rest(&mut self) {
        if self.is_talking && self.is_quiet() {
            let coming = lock(&self.coming);
            if *coming == 0 {
                (self.is_talking, self.held) = (false, None);
                (self.silence)(());
            }
        }
    }

    // The devices.

    fn lose(&mut self, number: u64, now: Instant) {
        if self.microphone.as_ref().is_some_and(|it| it.number == number) {
            self.microphone = None;
            self.devices.close_microphone();
        } else if self.loudspeakers.as_ref().is_some_and(|it| it.number == number) {
            self.stop_loudspeakers();
        } else {
            return;
        }
        self.echo = None;
        self.again = Some(now + SOON);
    }

    /// Opens what is needed with the devices of now.
    fn restart(&mut self, now: Instant) {
        self.again = None;
        let needs_loudspeakers = self.loudspeakers.is_none() && !self.is_quiet();
        let needs_microphone = self.is_open && (self.microphone.is_none() || self.last_sound + DEAD <= now);
        if needs_loudspeakers {
            self.dumb += 1;
            if self.dumb < TRIES { self.start_loudspeakers(now) } else { self.say_nothing() }
        }
        if needs_microphone {
            self.deaf += 1;
            self.microphone = None;
            self.devices.close_microphone();
            if self.deaf >= TRIES {
                self.fail(LOST);
            } else if self.start_microphone(now).is_err() {
                self.again = Some(now + LATER);
            }
        }
    }

    /// Nobody will ever hear it, so all has been said.
    fn say_nothing(&mut self) {
        let was_talking = self.is_talking;
        self.hush();
        (self.is_talking, self.dumb) = (was_talking, 0);
        self.rest();
    }
}

pub fn lock<T>(it: &Mutex<T>) -> MutexGuard<'_, T> {
    it.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::listener::Ask;
    use crate::mouth;

    /// What the devices do, for the test to see and to break.
    #[derive(Default)]
    struct Desk {
        microphone: Option<u64>,
        loudspeakers: Option<u64>,
        waiting: Waiting,
        microphone_trouble: Option<fn() -> Trouble>,
        has_no_loudspeakers: bool,
        opened: usize,
    }

    #[derive(Clone, Default)]
    struct Fake(Arc<Mutex<Desk>>);

    impl Devices for Fake {
        fn open_microphone(&mut self, number: u64) -> Result<u32, Trouble> {
            let mut desk = lock(&self.0);
            desk.opened += 1;
            if let Some(trouble) = desk.microphone_trouble {
                return Err(trouble());
            }
            desk.microphone = Some(number);
            Ok(16_000)
        }

        fn close_microphone(&mut self) {
            lock(&self.0).microphone = None;
        }

        fn open_loudspeakers(&mut self, number: u64, waiting: Waiting) -> Result<u32, Trouble> {
            let mut desk = lock(&self.0);
            if desk.has_no_loudspeakers {
                return Err(Trouble::Missing);
            }
            (desk.loudspeakers, desk.waiting) = (Some(number), waiting);
            Ok(24_000)
        }

        fn close_loudspeakers(&mut self) {
            lock(&self.0).loudspeakers = None;
        }
    }

    /// A room, and a clock that the test moves.
    struct Stage {
        room: Room<Fake>,
        fake: Fake,
        now: Instant,
        heard: Arc<Mutex<Vec<Heard>>>,
        silences: Arc<Mutex<usize>>,
        orders: Arc<Orders>,
        coming: Arc<Mutex<usize>>,
        /// Everything that came out of the loudspeakers.
        played: Vec<f32>,
    }

    impl Stage {
        fn new() -> Self {
            let (heard, silences) = (Arc::new(Mutex::new(Vec::new())), Arc::new(Mutex::new(0)));
            let (tell, silent) = (Arc::clone(&heard), Arc::clone(&silences));
            let tell: Tell<Heard> = Arc::new(move |heard| lock(&tell).push(heard));
            let (orders, coming, fake, now) =
                (Arc::new(Orders::default()), Arc::new(Mutex::new(0)), Fake::default(), Instant::now());
            let listener = Listener::new(&[], Arc::clone(&tell), |_: Ask| ());
            let silence = Arc::new(move |()| *lock(&silent) += 1);
            let room = Room::new(fake.clone(), listener, tell, Arc::clone(&orders), silence, Arc::clone(&coming), now);
            Self { room, fake, now, heard, silences, orders, coming, played: Vec::new() }
        }

        fn take(&mut self, event: Event) {
            self.room.take(event, self.now);
            self.room.look(self.now);
        }

        fn say(&mut self, text: &str) {
            *lock(&self.coming) += 1;
            self.take(Event::Say(text.into()));
        }

        /// Time goes by. Open devices work, 10 ms at a time.
        fn wait(&mut self, seconds: f64) {
            for _ in 0..(seconds * 100.0).round() as usize {
                self.now += Duration::from_millis(10);
                let (microphone, loudspeakers) = (self.microphone(), lock(&self.fake.0).loudspeakers);
                if let Some(number) = microphone {
                    self.take(Event::Captured(number, vec![0.0004; 160]));
                }
                if let Some(number) = loudspeakers {
                    let waiting = Arc::clone(&lock(&self.fake.0).waiting);
                    let count = lock(&waiting).len().min(240);
                    let mut samples: Vec<f32> = lock(&waiting).drain(..count).collect();
                    samples.resize(240, 0.0);
                    self.played.extend(&samples);
                    self.take(Event::Played(number, samples));
                }
                self.room.look(self.now);
            }
        }

        /// The voice makes a second of sound for the next sentence.
        fn make(&mut self) -> Option<String> {
            // No two samples are the same.
            self.make_of((1..=mouth::RATE).map(|i| i as f32 / 1e5).collect())
        }

        fn make_of(&mut self, sound: Vec<f32>) -> Option<String> {
            let (group, _) = self.orders.next(Duration::ZERO)?;
            self.take(Event::Made(group[0].number, sound));
            group.iter().for_each(|order| self.take(Event::Made(order.number, Vec::new())));
            Some(group.into_iter().map(|order| order.text).collect::<Vec<_>>().join(" "))
        }

        fn microphone(&self) -> Option<u64> {
            lock(&self.fake.0).microphone
        }

        fn is_loudspeaker_on(&self) -> bool {
            lock(&self.fake.0).loudspeakers.is_some()
        }

        fn silences(&self) -> usize {
            *lock(&self.silences)
        }

        fn failed(&self) -> Option<String> {
            lock(&self.heard).iter().find_map(|heard| match heard {
                Heard::Failed(reason) => Some(reason.clone()),
                _ => None,
            })
        }
    }

    #[test]
    fn nothing_runs_while_the_ears_are_closed_and_nothing_is_said() {
        let mut stage = Stage::new();
        stage.wait(1.0);
        assert!(stage.microphone().is_none() && !stage.is_loudspeaker_on() && stage.room.deadline().is_none());
        stage.take(Event::Open);
        stage.wait(1.0);
        assert!(stage.microphone().is_some() && !stage.is_loudspeaker_on());
        stage.take(Event::Close);
        assert!(stage.microphone().is_none() && stage.room.deadline().is_none());
        assert!(stage.failed().is_none());
    }

    #[test]
    fn a_computer_that_is_too_slow_says_so_and_still_speaks() {
        let mut stage = Stage::new();
        stage.take(Event::Speed(speed::TOO_SLOW + 1.0));
        assert!(stage.failed().is_none(), "nobody has asked it to listen");
        stage.take(Event::Open);
        assert!(stage.failed().unwrap().contains("too slow") && stage.microphone().is_none());
        stage.say("You can type to me.");
        stage.make();
        stage.wait(1.1);
        assert_eq!(stage.silences(), 1);
        // It may turn out while the ears are open.
        let mut stage = Stage::new();
        stage.take(Event::Open);
        stage.take(Event::Speed(speed::SLOW + 0.1));
        assert!(stage.failed().is_none() && stage.microphone().is_some());
        stage.take(Event::Speed(speed::TOO_SLOW + 1.0));
        assert!(stage.failed().is_some() && stage.microphone().is_none());
    }

    #[test]
    fn tells_when_all_has_been_said_and_then_the_loudspeakers_rest() {
        let mut stage = Stage::new();
        stage.say("Done.");
        stage.say("The video is ready.");
        assert_eq!(stage.make().as_deref(), Some("Done. The video is ready."));
        stage.wait(0.9);
        assert_eq!(stage.silences(), 0);
        stage.wait(0.2);
        assert_eq!(stage.silences(), 1);
        assert!(stage.is_loudspeaker_on());
        stage.wait(4.0);
        assert!(stage.silences() == 1 && !stage.is_loudspeaker_on());
    }

    #[test]
    fn a_hush_is_at_once_and_is_not_silence_by_itself() {
        let mut stage = Stage::new();
        stage.say("The green elephant walks over the bridge.");
        stage.make();
        stage.say("The yellow elephant follows it.");
        let (late, _) = stage.orders.next(Duration::ZERO).unwrap();
        stage.wait(0.3);
        stage.take(Event::Hush);
        assert!(lock(&lock(&stage.fake.0).waiting).is_empty());
        // Sound that was on its way is not heard any more.
        stage.take(Event::Made(late[0].number, vec![0.2; 100]));
        assert!(lock(&lock(&stage.fake.0).waiting).is_empty());
        stage.wait(1.0);
        assert_eq!(stage.silences(), 0);
        stage.say("Now it is something else.");
        assert_eq!(stage.make().as_deref(), Some("Now it is something else."));
        stage.wait(1.1);
        assert_eq!(stage.silences(), 1);
    }

    #[test]
    fn goes_on_in_the_middle_of_the_word_after_a_pause() {
        let mut stage = Stage::new();
        stage.take(Event::Open);
        stage.say("The green elephant walks over the bridge.");
        stage.make();
        stage.wait(0.3);
        let loudspeakers = lock(&stage.fake.0).loudspeakers;
        stage.take(Event::Pause);
        let before = stage.played.len();
        stage.wait(2.0);
        // What it gets to say in the meantime waits too.
        stage.say("The yellow elephant follows it.");
        stage.make_of(vec![0.5; 2_400]);
        stage.wait(6.0);
        assert!(
            stage.played.len() - before == 8 * 24_000 && stage.played[before..].iter().all(|sample| *sample == 0.0)
        );
        assert_eq!((lock(&stage.fake.0).loudspeakers, stage.silences()), (loudspeakers, 0), "they run on in silence");
        stage.take(Event::Resume);
        stage.wait(0.79);
        assert_eq!(stage.silences(), 0);
        stage.wait(0.1);
        assert_eq!(stage.silences(), 1);
        // Not a sample is lost, and none comes twice.
        let heard: Vec<f32> = stage.played.iter().copied().filter(|sample| *sample != 0.0).collect();
        let first: Vec<f32> = (1..=mouth::RATE).map(|i| i as f32 / 1e5).collect();
        assert!(heard == [first, vec![0.5; 2_400]].concat());
    }

    #[test]
    fn a_hush_in_a_pause_forgets_the_rest() {
        let mut stage = Stage::new();
        stage.say("The green elephant walks over the bridge.");
        stage.make();
        stage.wait(0.3);
        stage.take(Event::Pause);
        stage.take(Event::Hush);
        stage.played.clear();
        stage.say("Done.");
        stage.make_of(vec![0.5; 2_400]);
        stage.wait(0.2);
        assert!(stage.played.starts_with(&[0.5; 2_400]) && stage.silences() == 1);
    }

    /// The person speaks just when the last word has been said.
    #[test]
    fn a_pause_that_comes_too_late_swallows_nothing() {
        let mut stage = Stage::new();
        stage.say("Done.");
        stage.make();
        stage.wait(1.1);
        assert_eq!(stage.silences(), 1);
        stage.take(Event::Pause);
        stage.played.clear();
        stage.say("The video is ready.");
        stage.make_of(vec![0.5; 2_400]);
        stage.wait(0.2);
        assert!(stage.played.starts_with(&[0.5; 2_400]) && stage.silences() == 2);
    }

    #[test]
    fn a_pause_lasts_also_with_other_loudspeakers() {
        let mut stage = Stage::new();
        stage.say("Done.");
        stage.make_of(vec![0.5; 2_400]);
        stage.take(Event::Pause);
        let first = lock(&stage.fake.0).loudspeakers.unwrap();
        stage.take(Event::Lost(first));
        stage.wait(1.0);
        assert!(lock(&stage.fake.0).loudspeakers.is_some_and(|second| second != first));
        assert!(stage.played.iter().all(|sample| *sample == 0.0));
        stage.take(Event::Resume);
        stage.wait(0.2);
        assert_eq!(stage.played.iter().filter(|sample| **sample == 0.5).count(), 2_400);
        assert_eq!(stage.silences(), 1);
    }

    #[test]
    fn is_not_silent_while_a_sentence_is_on_its_way() {
        let mut stage = Stage::new();
        stage.say("Done.");
        stage.make();
        *lock(&stage.coming) += 1;
        stage.wait(2.0);
        assert_eq!(stage.silences(), 0);
        stage.take(Event::Say("The video is ready.".into()));
        stage.make();
        stage.wait(2.0);
        assert_eq!(stage.silences(), 1);
    }

    #[test]
    fn a_voice_that_fails_says_it_again_and_then_stays_away() {
        let mut stage = Stage::new();
        stage.say("Done.");
        for _ in 0..2 {
            assert_eq!(stage.orders.next(Duration::ZERO).unwrap().0[0].text, "Done.");
            stage.take(Event::Mute);
        }
        assert_eq!(stage.silences(), 0);
        assert!(stage.orders.next(Duration::ZERO).is_some());
        stage.take(Event::Mute);
        assert_eq!(stage.silences(), 1);
        stage.say("The video is ready.");
        assert!(stage.silences() == 2 && stage.orders.next(Duration::ZERO).is_none());
    }

    #[test]
    fn a_voice_that_hangs_does_not_hold_up_the_conversation() {
        let mut stage = Stage::new();
        stage.say("Done.");
        stage.wait(16.0);
        assert_eq!(stage.silences(), 1);
    }

    #[test]
    fn without_loudspeakers_all_is_soon_said() {
        let mut stage = Stage::new();
        lock(&stage.fake.0).has_no_loudspeakers = true;
        stage.take(Event::Open);
        stage.say("Done.");
        stage.make();
        stage.wait(10.0);
        assert!(stage.silences() == 1 && stage.failed().is_none() && stage.microphone().is_some());
    }

    #[test]
    fn says_what_is_wrong_with_the_microphone() {
        for (trouble, reason) in [
            ((|| Trouble::Missing) as fn() -> Trouble, "No microphone was found."),
            (|| Trouble::Forbidden, "Eyeline may not"),
        ] {
            let mut stage = Stage::new();
            lock(&stage.fake.0).microphone_trouble = Some(trouble);
            stage.take(Event::Open);
            assert!(stage.failed().unwrap().starts_with(reason));
            // It can be plugged in and opened again.
            lock(&stage.fake.0).microphone_trouble = None;
            stage.take(Event::Open);
            assert!(stage.microphone().is_some());
        }
    }

    #[test]
    fn goes_on_with_another_microphone_when_one_is_pulled_out() {
        let mut stage = Stage::new();
        stage.take(Event::Open);
        stage.wait(0.5);
        let first = stage.microphone().unwrap();
        stage.take(Event::Lost(first));
        assert!(stage.microphone().is_none());
        stage.wait(0.5);
        assert!(stage.microphone().is_some_and(|second| second != first));
        // The old one has nothing to say any more.
        stage.take(Event::Lost(first));
        assert!(stage.microphone().is_some() && stage.failed().is_none());
    }

    #[test]
    fn gives_up_when_no_microphone_comes_back() {
        let mut stage = Stage::new();
        stage.take(Event::Open);
        lock(&stage.fake.0).microphone_trouble = Some(|| Trouble::Missing);
        stage.take(Event::Lost(1));
        stage.wait(10.0);
        assert_eq!(stage.failed().as_deref(), Some(LOST));
        assert!(stage.room.deadline().is_none() && lock(&stage.fake.0).opened == TRIES);
    }

    #[test]
    fn wakes_a_microphone_that_has_stopped_without_a_word() {
        let mut stage = Stage::new();
        stage.take(Event::Open);
        let first = stage.microphone();
        // It is open, and gives nothing.
        for _ in 0..32 {
            stage.now += Duration::from_millis(100);
            stage.room.look(stage.now);
        }
        assert!(stage.microphone().is_some() && stage.microphone() != first);
    }

    #[test]
    fn says_so_when_speech_cannot_be_read() {
        let mut stage = Stage::new();
        // Nobody wants to know that while the ears are closed.
        stage.take(Event::Ready(false));
        assert!(stage.failed().is_none());
        stage.take(Event::Open);
        stage.take(Event::Ready(false));
        assert!(stage.failed().as_deref() == Some(DEAF) && stage.microphone().is_none());
    }
}

//! Checks that open no microphone and play nothing: recordings go to the ears as if somebody spoke them now.

use crate::devices::{Devices, Waiting};
use crate::echo::Echo;
use crate::listener::{Answer, Ask, Listener};
use crate::mouth::{Give, Mouth};
use crate::notes::HearingNotes;
use crate::owner::Owner;
use crate::room::{Event, Trouble, lock};
use crate::slicer::{Piece, RATE, Resampler, SIZE, Slicer};
use crate::words::{Fault, OwnEar, Reader, Reading};
use crate::{Known, Models, Settings, speed, start_with};
use eyeline_voice::orders::Orders;
use parts::{Ears, Heard, Tell};
use std::collections::VecDeque;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A recording: one channel, and how many samples a second.
#[derive(Clone, Debug)]
pub struct Recording {
    pub samples: Vec<f32>,
    pub rate: u32,
}

impl Recording {
    pub fn at_16000(&self) -> Vec<f32> {
        Resampler::new(self.rate, RATE).feed(&self.samples)
    }

    /// With two seconds of a quiet room after it.
    pub fn with_quiet(mut self) -> Self {
        let mut chance = Chance(99);
        self.samples.extend((0..self.rate * 2).map(|_| 0.0006 * chance.next()));
        self
    }
}

/// A microphone that hears a recording, `speed` times as fast as somebody speaks.
struct Tape {
    recording: Recording,
    speed: f64,
    events: Sender<Event>,
    /// Is told when it has come to its end.
    end: Sender<()>,
}

impl Devices for Tape {
    fn open_microphone(&mut self, number: u64) -> Result<u32, Trouble> {
        let (recording, speed, events, end) =
            (self.recording.clone(), self.speed, self.events.clone(), self.end.clone());
        let rate = recording.rate;
        std::thread::spawn(move || {
            let start = Instant::now();
            for (i, piece) in recording.samples.chunks(rate as usize / 20).enumerate() {
                if events.send(Event::Captured(number, piece.to_vec())).is_err() {
                    return;
                }
                let next = start + Duration::from_secs_f64(0.05 * (i + 1) as f64 / speed);
                std::thread::sleep(next.saturating_duration_since(Instant::now()));
            }
            let _ = end.send(());
        });
        Ok(rate)
    }

    fn close_microphone(&mut self) {}

    fn open_loudspeakers(&mut self, _: u64, _: Waiting) -> Result<u32, Trouble> {
        Err(Trouble::Missing)
    }

    fn close_loudspeakers(&mut self) {}
}

/// One model for many recordings.
struct Shared(Arc<Mutex<OwnEar>>);

impl Reader for Shared {
    fn get_ready(&mut self) -> Result<(), Fault> {
        lock(&self.0).get_ready()
    }

    fn read(&mut self, samples: &[f32]) -> Result<Reading, Fault> {
        lock(&self.0).read(samples)
    }
}

/// Nobody speaks here.
struct Silent;

impl Mouth for Silent {
    fn speak(&mut self, _: &Orders, _: &mut Give) -> Result<(), Fault> {
        Ok(())
    }
}

/// What the ears made of a recording.
#[derive(Clone, Debug, Default)]
pub struct Hearing {
    pub heard: Vec<Heard>,
    /// How long after the last word all words were known, and how long after it the person was thought to have finished.
    pub known: Duration,
    pub over: Duration,
    /// How long after the beginning each sentence was over.
    pub at: Vec<Duration>,
}

impl Hearing {
    pub fn said(&self) -> Vec<&str> {
        fn said(heard: &Heard) -> Option<&str> {
            if let Heard::Said(text) | Heard::Guess(text) = heard { Some(text) } else { None }
        }
        self.heard.iter().filter_map(said).collect()
    }
}

/// Plays recordings to the ears.
pub struct Listening {
    ear: Arc<Mutex<OwnEar>>,
    settings: Settings,
}

impl Listening {
    /// Loads the model, and says how long that took.
    pub fn new(settings: &Settings) -> Result<(Self, Duration), Fault> {
        let start = Instant::now();
        let mut ear = OwnEar::new(settings.runtime.clone(), settings.ears.clone(), &settings.names);
        ear.get_ready()?;
        Ok((Self { ear: Arc::new(Mutex::new(ear)), settings: settings.clone() }, start.elapsed()))
    }

    /// See `SoundEars::know`.
    pub fn know(&self, names: &[String]) {
        lock(&self.ear).know(names);
    }

    /// Whoever is known learns nothing along: these are recordings. If nobody is, it finds out whose Eyeline it is.
    fn owner(&self) -> Option<Known> {
        let settings = &self.settings;
        let (runtime, who, voice) = (&settings.runtime, &settings.who, settings.owner.as_ref()?);
        let owner = Owner::find(runtime, who, voice).or_else(|| Owner::open(runtime, who, voice))?;
        Some((Box::new(owner), settings.notes.as_ref().and_then(|place| HearingNotes::open(place))))
    }

    pub fn reader(&self) -> Box<dyn Reader> {
        Box::new(Shared(Arc::clone(&self.ear)))
    }

    /// With the voice of the owner in the settings it follows only them.
    pub fn hear(&self, recording: Recording, speed: f64) -> Hearing {
        let start = Instant::now();
        let all = Arc::new(Mutex::new((Hearing::default(), Instant::now())));
        let notes = Arc::clone(&all);
        let tell: Tell<Heard> = Arc::new(move |heard| {
            let mut notes = lock(&notes);
            let (hearing, last_word) = &mut *notes;
            match heard {
                Heard::Level(level) if level > 0.0 => *last_word = Instant::now(),
                Heard::Breath(_) => hearing.known = last_word.elapsed(),
                Heard::Said(_) | Heard::Guess(_) => {
                    hearing.over = last_word.elapsed();
                    hearing.at.push(start.elapsed().mul_f64(speed));
                }
                _ => {}
            }
            hearing.heard.push(heard);
        });
        let (end, ended) = channel();
        let tape = move |events| Tape { recording, speed, events, end };
        let models = Models { reader: self.reader(), speed: None, owner: self.owner(), mouth: Box::new(Silent) };
        let (mut ears, _voice) = start_with(tape, models, &self.settings.names, tell, Arc::new(|()| ()));
        ears.open();
        let _ = ended.recv();
        // The last words may still be read, but not for ever: a bump begins like a word and ends as nothing.
        let is_over = || {
            let last =
                |heard: &&Heard| matches!(heard, Heard::Begins | Heard::Said(_) | Heard::Guess(_) | Heard::Failed(_));
            !matches!(lock(&all).0.heard.iter().rev().find(last), Some(Heard::Begins))
        };
        let end = Instant::now() + Duration::from_secs(5);
        while !is_over() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20));
        }
        lock(&all).0.clone()
    }
}

/// How quick a computer is: how many seconds it needs for a look at a second of sound, and for reading one, and before that.
#[derive(Clone, Copy, Debug)]
pub struct Pace {
    pub look: f64,
    /// So many seconds more for each look, however short it is.
    pub before_look: f64,
    pub read: f64,
    pub before: f64,
}

/// What came out of a recording at that pace, each sentence with the second at which it was over, and what it took: how many
/// looks and readings, and how many seconds of sound they had.
#[derive(Clone, Debug, Default)]
pub struct Followed {
    pub said: Vec<(f64, String)>,
    pub looks: (usize, f64),
    pub readings: (usize, f64),
    /// When it found out whose Eyeline it is, if nobody's voice was known.
    pub knew_at: Option<f64>,
}

impl Listening {
    /// Plays a recording to the ears without a clock, as if this computer had another pace. The same recording gives the same
    /// sentences every time, whatever else this computer does. `is_for_eyeline`: whether the AI takes a sentence that is over
    /// at this second as its own.
    pub fn follow(
        &self,
        recording: &Recording,
        pace: Pace,
        is_for_eyeline: impl Fn(f64) -> bool,
    ) -> Result<Followed, Fault> {
        let ((tell, told), (ask, asked)) = (channel(), channel());
        let mut listener =
            Listener::new(&self.settings.names, Arc::new(move |heard| drop(tell.send(heard))), move |what| {
                drop(ask.send(what))
            });
        let mut owner = self.owner().map(|(owner, notes)| {
            if owner.knows() {
                listener.follow_owner(notes)
            } else {
                listener.seek_owner(notes)
            }
            owner
        });
        listener.be_patient(pace.before + pace.read * 4.0 > speed::SLOW);
        let (mut reader, mut followed) = (self.reader(), Followed::default());
        // Until when the reader and the one who looks are busy, and the answers that have not come yet.
        let (mut reads_until, mut looks_until) = (0.0_f64, 0.0_f64);
        let (mut answers, mut seen) = (VecDeque::new(), VecDeque::new());
        for (i, piece) in Slicer::default().cut(&recording.at_16000()).into_iter().enumerate() {
            let now = i as f64 * Piece::SECONDS;
            while let Some((_, answer)) = answers.pop_front_if(|(at, _)| *at <= now) {
                listener.take(answer)?;
            }
            while let Some((_, which, likeness)) = seen.pop_front_if(|(at, _, _)| *at <= now) {
                listener.see(which, likeness);
            }
            listener.hear_beside(piece, f64::INFINITY)?;
            for ask in asked.try_iter() {
                match ask {
                    Ask::Read(talk, sound) => {
                        let length = sound.len() as f64 / f64::from(RATE);
                        let seconds = pace.before + pace.read * length;
                        reads_until = reads_until.max(now) + seconds;
                        followed.readings = (followed.readings.0 + 1, followed.readings.1 + length);
                        answers.push_back((reads_until, Answer { talk, words: Some(reader.read(&sound)?), seconds }));
                    }
                    Ask::Look(which, sound) => {
                        let length = sound.len() as f64 / f64::from(RATE);
                        looks_until = looks_until.max(now) + pace.before_look + pace.look * length;
                        followed.looks = (followed.looks.0 + 1, followed.looks.1 + length);
                        seen.push_back((looks_until, which, owner.as_mut().and_then(|owner| owner.likeness(&sound))));
                    }
                    Ask::Ended(is_owners) => owner.iter_mut().for_each(|owner| owner.sentence_ended(is_owners)),
                    Ask::Meet(speech) => {
                        if owner.as_mut().is_some_and(|owner| owner.meet(&speech)) {
                            listener.has_found_owner();
                            followed.knew_at = Some(now);
                        }
                    }
                    Ask::Ready | Ask::Know(_) => {}
                }
            }
            for heard in told.try_iter() {
                if let Heard::Said(words) | Heard::Guess(words) = heard {
                    listener.learn(&words, is_for_eyeline(now));
                    followed.said.push((now, words));
                }
            }
        }
        Ok(followed)
    }
}

/// A room in which the voice comes out of the loudspeakers, runs around, and gets into the microphone.
pub struct Echoing {
    /// How long the sound is on its way through the computer, in seconds.
    pub late: f64,
    /// How loud the voice is at the microphone, in decibels below the loudest.
    pub loudness: f32,
    /// How much the loudspeakers bend it. 0 is not at all.
    pub bent: f32,
    /// Without any, the microphone hears the loudspeakers as if through a wire.
    pub has_walls: bool,
}

/// Numbers that look like chance and are the same every time.
struct Chance(u32);

impl Chance {
    /// Between -1 and 1.
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32 * 2.0 - 1.0
    }
}

/// So loud is the speech in a recording, without its pauses.
fn power(samples: &[f32]) -> f32 {
    let mut pieces: Vec<f32> = samples.chunks(SIZE).map(|piece| Piece::new(piece.to_vec()).loudness).collect();
    pieces.sort_by(f32::total_cmp);
    pieces.get(pieces.len() * 4 / 5).copied().unwrap_or(-100.0)
}

fn louder(samples: &[f32], to: f32) -> Vec<f32> {
    let gain = 10_f32.powf((to - power(samples)) / 20.0);
    samples.iter().map(|sample| sample * gain).collect()
}

impl Echoing {
    /// What of the voice arrives at the microphone.
    fn give_back(&self, voice: &[f32]) -> Vec<f32> {
        let mut chance = Chance(7);
        let bent: Vec<f32> = voice
            .iter()
            .map(|sample| if self.bent > 0.0 { (sample * self.bent).tanh() / self.bent } else { *sample })
            .collect();
        // First the straight way, then walls, then a tail that dies away in a third of a second.
        let tail = if self.has_walls { RATE as usize / 3 } else { 1 };
        let room: Vec<f32> = (0..tail)
            .map(|i| match i {
                0 => 1.0,
                _ if i % 173 == 0 => 0.5 * chance.next() * (-(i as f32) / 1_200.0).exp(),
                _ => 0.05 * chance.next() * (-(i as f32) / 800.0).exp(),
            })
            .collect();
        let late = (self.late * f64::from(RATE)) as usize;
        let mut out = vec![0.0; voice.len() + tail + late];
        for (i, sample) in bent.iter().enumerate().filter(|(_, sample)| **sample != 0.0) {
            for (to, weight) in out[i + late..].iter_mut().zip(&room) {
                *to += sample * weight;
            }
        }
        louder(&out, self.loudness)
    }
}

/// What the ears make of a voice in the loudspeakers and a person who speaks at the same time.
#[derive(Debug, Default)]
pub struct Judgement {
    /// Seconds at which somebody seemed to begin.
    pub begins: Vec<f64>,
    pub words: Vec<String>,
    pub said: Vec<String>,
    /// How loud the echo was that was left, in decibels, while nobody spoke: in the loudest twentieth of the time.
    pub left: f32,
}

/// `voice` and `person` have 16,000 samples a second. The person begins `at` seconds after the voice.
pub fn judge_echo(
    reader: &mut dyn Reader,
    room: &Echoing,
    voice: &[f32],
    sentences: &str,
    person: Option<(&[f32], f64, f32)>,
    with_echo_taken_out: bool,
) -> Result<Judgement, Fault> {
    let mut chance = Chance(99);
    let second = RATE as usize;
    // One second of quiet, the voice, two seconds of quiet.
    let played = [vec![0.0; second], voice.to_vec(), vec![0.0; 2 * second]].concat();
    let mut heard = room.give_back(&played);
    heard.iter_mut().for_each(|sample| *sample += 0.0006 * chance.next());
    if let Some((person, at, loudness)) = person {
        let from = second + (at * f64::from(RATE)) as usize;
        heard.resize(heard.len().max(from + person.len() + 2 * second), 0.0);
        heard[from..].iter_mut().zip(louder(person, loudness)).for_each(|(sample, more)| *sample += more);
    }

    let (tell, told) = channel();
    let (ask, asked) = channel();
    let mut listener =
        Listener::new(&[], Arc::new(move |heard| drop(tell.send(heard))), move |what| drop(ask.send(what)));
    listener.expect(sentences, true);
    let (mut echo, mut slicer, mut judgement) = (Echo::default(), Slicer::default(), Judgement::default());
    let mut left = Vec::new();
    let mut given = 0;
    for (i, piece) in heard.chunks(160).enumerate() {
        // The loudspeakers ask for more at another beat, and the threads do not wake up at the same time.
        while given < (i * 160 + 320 + (chance.next().abs() * 160.0) as usize).min(played.len()) {
            let next = (given + 341).min(played.len());
            echo.play(&played[given..next]);
            given = next;
        }
        for piece in slicer.cut(piece) {
            let piece = if with_echo_taken_out { echo.clean(&piece) } else { piece };
            let now = i as f64 / 100.0;
            if now > 1.0 {
                left.push(piece.loudness);
            }
            listener.hear_beside(piece, if with_echo_taken_out { echo.since_sound() } else { f64::INFINITY })?;
            while let Ok(ask) = asked.try_recv() {
                if let Ask::Read(talk, sound) = ask {
                    listener.take(Answer { talk, words: Some(reader.read(&sound)?), seconds: 0.0 })?;
                }
            }
            for heard in told.try_iter() {
                match heard {
                    Heard::Begins => judgement.begins.push(now - 1.0),
                    Heard::Words(words) => judgement.words.push(words),
                    Heard::Said(words) | Heard::Guess(words) => judgement.said.push(words),
                    _ => {}
                }
            }
        }
    }
    left.sort_by(f32::total_cmp);
    judgement.left = left[left.len() * 19 / 20];
    Ok(judgement)
}

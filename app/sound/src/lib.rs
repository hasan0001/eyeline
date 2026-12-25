//! The ears and the voice of the eye: microphone and loudspeakers, when somebody speaks, words, and the voice. Everything
//! happens on this computer.
//!
//! `start` gives both. One thread owns them and the devices, one reads speech, and one makes the sound of the voice. They wait
//! without doing anything while there is nothing to hear or say.

#[cfg_attr(not(any(target_os = "linux", windows, test)), path = "calls/none.rs")]
pub mod calls;
mod calm;
pub mod checks;
mod devices;
mod echo;
mod first;
mod follow;
mod hints;
mod listener;
mod live;
mod mel;
mod mouth;
mod names;
mod nearness;
mod notes;
mod own_voice;
pub mod owner;
mod pace;
mod parakeet;
mod room;
mod second_look;
mod slicer;
pub mod speed;
mod tidy;
mod transcript;
mod turn;
pub mod wav;
pub mod whose;
#[cfg(test)]
mod with_models;
mod words;

use devices::{Chosen, Devices};
use eyeline_voice::orders::Orders;
use listener::{Answer, Ask, Listener};
use mouth::{Mouth, Phonon};
use notes::HearingNotes;
use owner::{KnowsVoice, Owner};
use parts::{Ears, Heard, Tell, Voice};
use room::{Event, Room, lock};
use speed::Trial;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub use mouth::SPEAKERS;
pub use parakeet::lighten;
pub use words::{Fault, OwnEar, Reader, Reading};

/// Where everything lies, and what the person has chosen.
#[derive(Clone, Debug)]
pub struct Settings {
    /// The library of ONNX Runtime: `onnxruntime.dll`, `libonnxruntime.so` or `libonnxruntime.dylib`.
    pub runtime: PathBuf,
    /// The folder with the files of Parakeet. The light ones are taken if they are there, see `lighten`.
    pub ears: PathBuf,
    /// The folder with the files of Phonon.
    pub voice: PathBuf,
    /// One of `SPEAKERS`, or else the first of them speaks.
    pub speaker: Option<String>,
    /// Names are written the way they are given here: "ClickUp", not "click up".
    pub names: Vec<String>,
    /// The folder with the network that tells voices apart, see `whose::lighten`.
    pub who: PathBuf,
    /// The file with the voice of the owner. When it is there, the ears follow only them among others. When it is not, they
    /// find out whose Eyeline it is from the first sentences, write it, and tell `Heard::KnowsOwner`.
    pub owner: Option<PathBuf>,
    /// Where the ears write down how sure they were whose voice it was: numbers only.
    pub notes: Option<PathBuf>,
    /// The file that keeps how quick this computer is, see `speed`. Without it the ears find that out as they go.
    pub speed: Option<PathBuf>,
}

impl Settings {
    /// Everything lies in one folder: the library of ONNX Runtime, "ears", "voice" and "who".
    pub fn beside(folder: &Path) -> Self {
        let runtime = format!("{}onnxruntime{}", std::env::consts::DLL_PREFIX, std::env::consts::DLL_SUFFIX);
        Self {
            runtime: folder.join(runtime),
            ears: folder.join("ears"),
            voice: folder.join("voice"),
            speaker: None,
            names: Vec::new(),
            who: folder.join("who"),
            owner: None,
            notes: None,
            speed: None,
        }
    }
}

/// Starts the ears, which are closed, and the voice. `on_silence` is told when everything has been said, but not after a hush.
/// It is never told while a sentence is on its way to the voice.
pub fn start(settings: Settings, on_heard: Tell<Heard>, on_silence: Tell<()>) -> (SoundEars, SoundVoice) {
    let models = Models {
        owner: known(&settings),
        reader: Box::new(OwnEar::new(settings.runtime, settings.ears, &settings.names)),
        speed: settings.speed,
        mouth: Box::new(Phonon { folder: settings.voice, speaker: mouth::speaker(settings.speaker.as_deref()) }),
    };
    start_with(Chosen::new, models, &settings.names, on_heard, on_silence)
}

/// What the threads work with.
struct Models {
    reader: Box<dyn Reader>,
    speed: Option<PathBuf>,
    /// Without it nobody's voice is looked at.
    owner: Option<Known>,
    mouth: Box<dyn Mouth>,
}

/// Somebody who knows the owner's voice or learns it, and where that is written down.
type Known = (Box<dyn KnowsVoice>, Option<HearingNotes>);

fn known(settings: &Settings) -> Option<Known> {
    let owner = Owner::open(&settings.runtime, &settings.who, settings.owner.as_ref()?)?;
    Some((Box::new(owner), settings.notes.as_ref().and_then(|place| HearingNotes::open(place))))
}

/// The same with any devices and any models.
fn start_with<D: Devices>(
    devices: impl FnOnce(Sender<Event>) -> D + Send + 'static,
    models: Models,
    names: &[String],
    on_heard: Tell<Heard>,
    on_silence: Tell<()>,
) -> (SoundEars, SoundVoice) {
    let (events, happened) = channel();
    let (ask, asked) = channel();
    let orders = Arc::new(Orders::default());
    let coming = Arc::new(Mutex::new(0));
    let knows_owner = Arc::new(AtomicBool::new(false));
    let line =
        Arc::new(Line { events: events.clone(), coming: Arc::clone(&coming), knows_owner: Arc::clone(&knows_owner) });

    let Models { reader, speed, owner, mouth } = models;
    let (seconds, trial) = speed.map_or((None, None), speed::open);
    if let Some(seconds) = seconds {
        let _ = events.send(Event::Speed(seconds));
    }
    let answers = events.clone();
    std::thread::spawn(move || read(reader, trial, &asked, &answers));
    let (work, sound) = (Arc::clone(&orders), events.clone());
    std::thread::spawn(move || speak(mouth, &work, &sound));
    // Looks at voices are quick and must not wait for the words.
    let (look, to_look) = channel();
    let mut listener = Listener::new(names, Arc::clone(&on_heard), move |what| match what {
        Ask::Look(..) | Ask::Ended(_) | Ask::Meet(_) => drop(look.send(what)),
        _ => drop(ask.send(what)),
    });
    if let Some((owner, notes)) = owner {
        if owner.knows() {
            knows_owner.store(true, Relaxed);
            listener.follow_owner(notes);
        } else {
            listener.seek_owner(notes);
        }
        let looked = events.clone();
        std::thread::spawn(move || know(owner, &knows_owner, &to_look, &looked));
    }
    std::thread::spawn(move || {
        let mut room = Room::new(devices(events), listener, on_heard, orders, on_silence, coming, Instant::now());
        live(&mut room, &happened);
    });
    (SoundEars(Arc::clone(&line)), SoundVoice(line))
}

/// The way to the thread that owns the room. The room ends when both ends of it are gone.
struct Line {
    events: Sender<Event>,
    coming: Arc<Mutex<usize>>,
    /// Also when they have learnt that while they run.
    knows_owner: Arc<AtomicBool>,
}

impl Drop for Line {
    fn drop(&mut self) {
        let _ = self.events.send(Event::End);
    }
}

/// Every clone is the same ears, for example to tell them names while somebody else opens and closes them.
#[derive(Clone)]
pub struct SoundEars(Arc<Line>);
pub struct SoundVoice(Arc<Line>);

impl SoundEars {
    /// Names that may be said from now on, at any time: the apps on this computer, written as the person reads them. They take
    /// the place of those that were told before, but not of `Settings::names`. Words that only sound like one are written as
    /// the name if it fits to the sound nearly as well.
    pub fn know(&self, names: Vec<String>) {
        let _ = self.0.events.send(Event::Know(names));
    }
}

impl Ears for SoundEars {
    /// When they cannot be opened, `Heard::Failed` says why.
    fn open(&mut self) {
        let _ = self.0.events.send(Event::Open);
    }

    fn close(&mut self) {
        let _ = self.0.events.send(Event::Close);
    }

    fn learn(&mut self, sentence: &str, was_for_eyeline: bool) {
        let _ = self.0.events.send(Event::Learn(sentence.to_owned(), was_for_eyeline));
    }

    fn knows_owner(&self) -> bool {
        self.0.knows_owner.load(Relaxed)
    }

    fn set_hears_anybody(&mut self, on: bool) {
        let _ = self.0.events.send(Event::HearAnybody(on));
    }
}

impl Voice for SoundVoice {
    fn say(&mut self, sentence: &str) {
        *lock(&self.0.coming) += 1;
        let _ = self.0.events.send(Event::Say(sentence.to_owned()));
    }

    fn hush(&mut self) {
        let _ = self.0.events.send(Event::Hush);
    }

    fn pause(&mut self) {
        let _ = self.0.events.send(Event::Pause);
    }

    fn resume(&mut self) {
        let _ = self.0.events.send(Event::Resume);
    }
}

fn live<D: Devices>(room: &mut Room<D>, happened: &Receiver<Event>) {
    loop {
        let event = match room.deadline() {
            Some(at) => happened.recv_timeout(at.saturating_duration_since(Instant::now())),
            None => happened.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match event {
            Ok(event) => {
                let is_end = matches!(event, Event::End);
                room.take(event, Instant::now());
                if is_end {
                    return;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        room.look(Instant::now());
    }
}

/// After so long without speech the models are let go of. They are back before the first words are over.
const RESTS: Duration = Duration::from_secs(300);

/// `trial`: it is not known yet how quick this computer is. That is found out while there is nothing to read.
fn read(mut reader: Box<dyn Reader>, mut trial: Option<Trial>, asked: &Receiver<Ask>, events: &Sender<Event>) {
    let mut is_resting = true;
    loop {
        let ask = match &trial {
            Some(trial) => asked.recv_timeout(trial.rest()),
            None if is_resting => asked.recv().map_err(|_| RecvTimeoutError::Disconnected),
            None => asked.recv_timeout(RESTS),
        };
        let event = match ask.map_err(|why| (why, &mut trial)) {
            Err((RecvTimeoutError::Disconnected, _)) => return,
            Err((RecvTimeoutError::Timeout, Some(it))) => {
                is_resting = false;
                match tried(|| it.go_on(&mut *reader)) {
                    Some(None) => continue,
                    end => {
                        trial = None;
                        // When it cannot read at all, that is told as soon as somebody opens the ears.
                        let Some(seconds) = end.flatten() else { continue };
                        Event::Speed(seconds)
                    }
                }
            }
            Err((RecvTimeoutError::Timeout, None)) => {
                reader.rest();
                is_resting = true;
                continue;
            }
            Ok(Ask::Ready) => Event::Ready(tried(|| reader.get_ready()).is_some()),
            Ok(Ask::Know(names)) => {
                reader.know(&names);
                continue;
            }
            // That is for the other thread.
            Ok(Ask::Look(..) | Ask::Ended(_) | Ask::Meet(_)) => continue,
            Ok(Ask::Read(talk, sound)) => {
                let start = Instant::now();
                let words = tried(|| reader.read(&sound));
                Event::Read(Answer { talk, words, seconds: start.elapsed().as_secs_f64() })
            }
        };
        is_resting = false;
        if events.send(event).is_err() {
            return;
        }
    }
}

/// Looks at voices, one after the other. On a small computer the words are more urgent.
fn know(mut owner: Box<dyn KnowsVoice>, knows: &AtomicBool, asked: &Receiver<Ask>, events: &Sender<Event>) {
    calm::step_back();
    let mut is_resting = true;
    loop {
        let look = if is_resting { asked.recv().ok() } else { asked.recv_timeout(RESTS).ok() };
        let event = match look {
            Some(Ask::Look(which, sound)) => Event::Looked(which, tried(|| Ok(owner.likeness(&sound))).flatten()),
            Some(Ask::Meet(speech)) => {
                is_resting = false;
                if tried(|| Ok(owner.meet(&speech))) != Some(true) {
                    continue;
                }
                knows.store(true, Relaxed);
                Event::KnowsOwner
            }
            Some(Ask::Ended(is_owners)) => {
                owner.sentence_ended(is_owners);
                continue;
            }
            Some(_) => continue,
            None if is_resting => return,
            None => {
                owner.rest();
                is_resting = true;
                continue;
            }
        };
        is_resting = false;
        if events.send(event).is_err() {
            return;
        }
    }
}

fn speak(mut mouth: Box<dyn Mouth>, orders: &Orders, events: &Sender<Event>) {
    let mut give = |number, samples: &[f32]| Ok(events.send(Event::Made(number, samples.to_vec()))?);
    // The first time it gets ready at once, and then it waits until there is something to say.
    loop {
        if tried(|| mouth.speak(orders, &mut give)).is_none() && events.send(Event::Mute).is_err() {
            return;
        }
        if !orders.wait() {
            return;
        }
    }
}

/// Neither a fault nor a panic in a model may end the eye.
fn tried<T>(work: impl FnOnce() -> Result<T, Fault>) -> Option<T> {
    match catch_unwind(AssertUnwindSafe(work)) {
        Ok(Ok(it)) => Some(it),
        Ok(Err(fault)) => {
            eprintln!("eye-sound: {fault}");
            None
        }
        Err(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::Waiting;
    use crate::owner::ENOUGH;
    use crate::room::Trouble;

    /// A microphone that somebody speaks into through the events.
    struct Bare;

    impl Devices for Bare {
        fn open_microphone(&mut self, _: u64) -> Result<u32, Trouble> {
            Ok(16_000)
        }
        fn close_microphone(&mut self) {}
        fn open_loudspeakers(&mut self, _: u64, _: Waiting) -> Result<u32, Trouble> {
            Err(Trouble::Missing)
        }
        fn close_loudspeakers(&mut self) {}
    }

    struct Reads;

    impl Reader for Reads {
        fn get_ready(&mut self) -> Result<(), Fault> {
            Ok(())
        }
        fn read(&mut self, _: &[f32]) -> Result<Reading, Fault> {
            Ok("Open the folder.".into())
        }
    }

    struct Says;

    impl Mouth for Says {
        fn speak(&mut self, _: &Orders, _: &mut mouth::Give) -> Result<(), Fault> {
            Ok(())
        }
    }

    /// Is sure after the second sentence.
    struct Meets(usize);

    impl KnowsVoice for Meets {
        fn likeness(&mut self, _: &[f32]) -> Option<f32> {
            Some(0.9)
        }
        fn knows(&self) -> bool {
            self.0 >= 2
        }
        fn meet(&mut self, speech: &[f32]) -> bool {
            assert!((8_000..=ENOUGH).contains(&speech.len()));
            self.0 += 1;
            self.knows()
        }
    }

    #[test]
    fn finds_out_whose_it_is_and_tells_that_once() {
        let (tell, told) = channel();
        let (give, given) = channel();
        let devices = move |events: Sender<Event>| {
            let _ = give.send(events);
            Bare
        };
        let models = Models {
            reader: Box::new(Reads),
            speed: None,
            owner: Some((Box::new(Meets(0)), None)),
            mouth: Box::new(Says),
        };
        let on_heard = Arc::new(move |heard| drop(tell.send(heard)));
        let (mut ears, voice) = start_with(devices, models, &[], on_heard, Arc::new(|()| ()));
        // The ears go on alone where another voice speaks.
        drop(voice);
        let microphone = given.recv_timeout(Duration::from_secs(5)).unwrap();
        ears.open();
        let mut news = 0;
        for sentence in 0..4 {
            assert_eq!(ears.knows_owner(), sentence >= 2);
            for i in 0..60 {
                let sound = (0..800).map(|k| if i < 20 { (k as f32 * 0.3).sin() * 0.2 } else { 0.0004 }).collect();
                microphone.send(Event::Captured(1, sound)).unwrap();
            }
            // The news comes with the second sentence, before the third.
            loop {
                match told.recv_timeout(Duration::from_secs(5)).expect("it did not hear the sentence") {
                    Heard::Said(text) => {
                        ears.learn(&text, true);
                        if sentence != 1 {
                            break;
                        }
                    }
                    Heard::KnowsOwner => {
                        news += 1;
                        break;
                    }
                    _ => {}
                }
            }
        }
        std::thread::sleep(Duration::from_millis(50));
        assert!(news == 1 && !told.try_iter().any(|heard| heard == Heard::KnowsOwner));
    }

    #[test]
    fn measures_once_how_quick_this_computer_is() {
        let folder = std::env::temp_dir().join(format!("eyeline-quick-{}", std::process::id()));
        let place = folder.join("speed");
        let start = || {
            let models =
                Models { reader: Box::new(Reads), speed: Some(place.clone()), owner: None, mouth: Box::new(Says) };
            start_with(|_| Bare, models, &[], Arc::new(|_| ()), Arc::new(|()| ()))
        };
        let all = start();
        let end = Instant::now() + Duration::from_secs(5);
        while speed::kept(&place).is_none() {
            assert!(Instant::now() < end, "it never measured");
            std::thread::sleep(Duration::from_millis(5));
        }
        drop(all);
        // It has been slow at every start, and that is believed.
        std::fs::write(&place, format!("{} 9.00 {}\n", env!("CARGO_PKG_VERSION"), speed::STARTS)).unwrap();
        let (tell, told) = channel();
        let models = Models { reader: Box::new(Reads), speed: Some(place.clone()), owner: None, mouth: Box::new(Says) };
        let on_heard = Arc::new(move |heard| drop(tell.send(heard)));
        let (mut ears, _voice) = start_with(|_| Bare, models, &[], on_heard, Arc::new(|()| ()));
        ears.open();
        let heard = told.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(matches!(heard, Heard::Failed(reason) if reason.contains("too slow")));
        std::fs::remove_dir_all(folder).unwrap();
    }
}

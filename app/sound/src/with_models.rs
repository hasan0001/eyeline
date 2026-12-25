//! The ears with their own model, and the voice of the eye as the person who speaks to them. Nothing is played. They need a
//! folder with everything in it, see `Settings::beside`:
//!
//! `EYELINE_SOUND=folder cargo test --release -p eye-sound -- --ignored`

use crate::checks::{Echoing, Hearing, Listening, Pace, Recording, judge_echo};
use crate::devices::{Devices, Source, Waiting};
use crate::mouth::{Mouth, Phonon, RATE, SPEAKERS, speaker};
use crate::owner::{learn, speech};
use crate::room::{Event, Trouble, lock};
use crate::slicer::Resampler;
use crate::whose::Whose;
use crate::{Models, Settings, SoundEars, SoundVoice, known, start_with};
use eyeline_voice::orders::Orders;
use parts::{Ears, Heard, Voice};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Some seconds of what somebody does.
enum Do<'a> {
    Say(&'a str, f32),
    /// Somebody else in the room.
    Other(&'a str, f32),
    BeQuiet(f64),
    Bump,
}

fn settings() -> Settings {
    let folder = std::env::var("EYELINE_SOUND").expect("EYELINE_SOUND has to name the folder with the models");
    Settings { names: vec!["ClickUp".into()], ..Settings::beside(&PathBuf::from(folder)) }
}

fn speak(text: &str) -> Vec<f32> {
    speak_as(speaker(None), text)
}

fn speak_as(speaker: &'static str, text: &str) -> Vec<f32> {
    let orders = Orders::default();
    orders.add(&format!("say 1 {text}"));
    let mut all = Vec::new();
    let mut mouth = Phonon { folder: settings().voice, speaker };
    let end = mouth.speak(&orders, &mut |_, samples| {
        all.extend_from_slice(samples);
        if samples.is_empty() { Err("that is all".into()) } else { Ok(()) }
    });
    assert!(end.is_err_and(|end| end.to_string() == "that is all"));
    all
}

fn hear(deeds: &[Do]) -> Hearing {
    let (listening, _) = Listening::new(&settings()).unwrap();
    listening.hear(play(deeds), 2.0)
}

fn play(deeds: &[Do]) -> Recording {
    let mut state = 1_u32;
    let mut noise = |loudness: f32| {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        ((state >> 8) as f32 / 8_388_608.0 - 1.0) * loudness
    };
    let mut samples = Vec::new();
    for deed in deeds {
        match deed {
            Do::Say(text, volume) => samples.extend(speak(text).iter().map(|sample| sample * volume)),
            Do::Other(text, volume) => samples.extend(speak_as("harper", text).iter().map(|sample| sample * volume)),
            Do::BeQuiet(seconds) => samples.extend((0..(seconds * f64::from(RATE)) as usize).map(|_| noise(0.001))),
            Do::Bump => samples.extend((0..6_000).map(|i| noise(0.4) * (-(i as f32) / 900.0).exp())),
        }
    }
    Recording { samples, rate: RATE }
}

/// Everything as in `settings`, and the ears have learnt the voice of this speaker. It lies in the folder that comes with it.
fn settings_of(owner: &'static str) -> (Settings, PathBuf) {
    let mut settings = settings();
    let sentences = [
        "The calendar is on the left side of the screen.",
        "Please move the second clip a little to the right.",
        "I would like to see the numbers of last week.",
        "Can you read the last message to me again?",
        "After lunch I want to finish the long letter to a friend.",
        "There are three open windows, and I only need the one in the middle.",
    ];
    let sound = |text: &&str| speech(&Resampler::new(RATE, 16_000).feed(&speak_as(owner, text)));
    let sounds: Vec<Vec<f32>> = sentences.iter().map(sound).collect();
    let mut whose = Whose::open(&settings.runtime, &settings.who).unwrap();
    let folder = std::env::temp_dir().join(format!("eyeline-voice-of-{owner}-{}", std::process::id()));
    let file = folder.join("my-voice.json");
    learn(&sounds, |sound| whose.look(sound)).unwrap().keep(&file).unwrap();
    settings.owner = Some(file);
    (settings, folder)
}

/// Somebody talks before the owner and after them without a pause. Only the owner is heard, and what they say is whole.
#[test]
#[ignore = "needs the models"]
fn follows_its_owner_among_others() {
    let (settings, folder) = settings_of(speaker(None));
    let (listening, _) = Listening::new(&settings).unwrap();
    let hearing = listening.hear(
        play(&[
            Do::Other("He never came back to the little house by the river.", 0.5),
            Do::Say("Open the calendar and show me tomorrow.", 0.5),
            Do::Other("And nobody knew where the old man had gone that night.", 0.5),
            Do::BeQuiet(1.8),
            Do::Say("Scroll down.", 1.0),
            Do::BeQuiet(1.8),
        ]),
        1.0,
    );
    std::fs::remove_dir_all(folder).unwrap();
    let said = hearing.said();
    assert!(said.len() == 2 && said[1] == "Scroll down.", "{said:?}");
    assert!(said[0].to_lowercase().contains("open the calendar and show me tomorrow"), "{said:?}");
    let is_theirs = |heard: &Heard| matches!(heard, Heard::Words(words) if ["river", "house", "night"].iter().any(|word| words.contains(word)));
    assert!(!hearing.heard.iter().any(is_theirs), "{:?}", hearing.heard);
}

/// Somebody else speaks right before the owner and right after them, and this computer is slow: each look at a voice takes that
/// much longer. Before, the first words of the owner were gone then.
#[test]
#[ignore = "needs the models"]
fn loses_no_first_word_on_a_slow_computer() {
    let (settings, folder) = settings_of("miles");
    let (listening, _) = Listening::new(&settings).unwrap();
    let say =
        |who: &'static str, text: &str| speak_as(who, text).iter().map(|sample| sample * 0.5).collect::<Vec<f32>>();
    let quiet = play(&[Do::BeQuiet(3.0)]).samples;
    let samples = [
        say("miles", "The calendar is on the left side of the screen."),
        quiet.clone(),
        say("zoey", "He never came back to the little house by the river."),
        say("miles", "Open the calendar and show me tomorrow."),
        say("zoey", "And nobody knew where the old man had gone that night."),
        quiet,
    ];
    let recording = Recording { samples: samples.concat(), rate: RATE };
    for before_look in [0.0, 0.4, 0.7] {
        let pace = Pace { look: 0.03, before_look, read: 0.05, before: 0.06 };
        let followed = listening.follow(&recording, pace, |_| true).unwrap();
        let said: Vec<String> =
            followed.said.iter().map(|(_, said)| said.to_lowercase().replace([',', '.'], "")).collect();
        assert_eq!(
            said[1..],
            ["open the calendar and show me tomorrow"],
            "looks take {before_look} s longer: {said:?}"
        );
    }
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
#[ignore = "needs the models"]
fn hears_a_command_in_the_breath_after_it() {
    let hearing = hear(&[Do::BeQuiet(0.5), Do::Say("Go to the next tab.", 1.0), Do::BeQuiet(1.7)]);
    assert_eq!(hearing.said(), ["Go to the next tab."]);
    let is_breath = |heard: &Heard| *heard == Heard::Breath("Go to the next tab.".into());
    assert!(hearing.heard.iter().any(is_breath), "{:?}", hearing.heard);
}

#[test]
#[ignore = "needs the models"]
fn hears_quiet_people() {
    let hearing = hear(&[Do::Say("Open click up and show me my inbox.", 0.04), Do::BeQuiet(1.7)]);
    assert_eq!(hearing.said(), ["Open ClickUp and show me my inbox."]);
}

#[test]
#[ignore = "needs the models"]
fn hears_one_thought_over_a_pause_and_then_the_next() {
    let hearing = hear(&[
        Do::Say("Move this clip to the end, and", 1.0),
        Do::BeQuiet(0.9),
        Do::Say("then open click up.", 1.0),
        Do::BeQuiet(1.7),
        Do::Say("What time is it now?", 1.0),
        Do::BeQuiet(1.7),
    ]);
    let said = hearing.said();
    assert!(said.len() == 2 && said[0].starts_with("Move this clip to the end"), "{said:?}");
    assert!(said[0].ends_with("open ClickUp.") && said[1] == "What time is it now?", "{said:?}");
}

/// Longer than the model takes at once.
#[test]
#[ignore = "needs the models"]
fn loses_nothing_of_a_long_story() {
    let story = [
        "First open the folder with the pictures of last summer and look for the one with the red boat on the lake,",
        "then make a copy of it because I want to keep the old one as it is, and write the name of the town under it in small",
        "white letters, and when all of that is done send me a short message so that I know that I can print it tomorrow morning.",
    ];
    let hearing = hear(&[Do::Say(&story.join(" "), 1.0), Do::BeQuiet(2.0)]);
    let all = hearing.said().join(" ").to_lowercase();
    for words in [
        "pictures of last summer",
        "red boat on the lake",
        "keep the old one",
        "name of the town",
        "white letters",
        "short message",
        "tomorrow morning",
    ] {
        assert!(all.contains(words), "\"{words}\" is missing in: {all}");
    }
}

#[test]
#[ignore = "needs the models"]
fn hears_no_words_in_a_bump() {
    let hearing = hear(&[Do::BeQuiet(0.5), Do::Bump, Do::BeQuiet(1.7)]);
    assert!(hearing.said().is_empty(), "{:?}", hearing.said());
}

/// Loudspeakers and a microphone that share the air, 48,000 samples a second.
#[derive(Default)]
struct Air {
    microphone: Option<u64>,
    loudspeakers: Option<(u64, Source)>,
    /// What is played is on its way to the microphone, and comes there so much louder or quieter.
    way: VecDeque<f32>,
    gain: f32,
    /// What a person beside them says.
    person: VecDeque<f32>,
    /// Everything that came out of the loudspeakers.
    played: Vec<f32>,
}

#[derive(Clone)]
struct Desk(Arc<Mutex<Air>>);

impl Desk {
    /// The sound of the loudspeakers comes back after so many samples.
    fn new(events: Sender<Event>, late: usize, gain: f32) -> Self {
        let desk = Self(Arc::new(Mutex::new(Air { way: vec![0.0; late].into(), gain, ..Air::default() })));
        let air = Arc::downgrade(&desk.0);
        std::thread::spawn(move || {
            let mut next = Instant::now();
            while let Some(air) = air.upgrade() {
                let mut air = lock(&air);
                let gain = air.gain;
                let played = air.loudspeakers.as_mut().map(|(number, source)| (*number, source.next(480)));
                air.played.extend(played.iter().flat_map(|(_, sound)| sound));
                air.way.extend(played.as_ref().map_or(&vec![0.0; 480], |(_, sound)| sound).iter().map(|s| s * gain));
                let heard: Vec<f32> = (0..480)
                    .map(|i| {
                        let noise = if i % 7 < 3 { 0.0005 } else { -0.0004 };
                        air.way.pop_front().unwrap_or(0.0) + air.person.pop_front().unwrap_or(0.0) + noise
                    })
                    .collect();
                if let Some((number, sound)) = played {
                    let _ = events.send(Event::Played(number, sound));
                }
                if let Some(number) = air.microphone {
                    let _ = events.send(Event::Captured(number, heard));
                }
                drop(air);
                next += Duration::from_millis(10);
                std::thread::sleep(next.saturating_duration_since(Instant::now()));
            }
        });
        desk
    }
}

impl Devices for Desk {
    fn open_microphone(&mut self, number: u64) -> Result<u32, Trouble> {
        lock(&self.0).microphone = Some(number);
        Ok(48_000)
    }

    fn close_microphone(&mut self) {
        lock(&self.0).microphone = None;
    }

    fn open_loudspeakers(&mut self, number: u64, waiting: Waiting) -> Result<u32, Trouble> {
        lock(&self.0).loudspeakers = Some((number, Source::new(waiting, 48_000)));
        Ok(48_000)
    }

    fn close_loudspeakers(&mut self) {
        lock(&self.0).loudspeakers = None;
    }
}

fn models(listening: &Listening, mouth: Phonon) -> Models {
    Models { reader: listening.reader(), speed: None, owner: None, mouth: Box::new(mouth) }
}

/// Everything together and as fast as in life, but for the devices. The ears are open.
struct Together {
    _ears: SoundEars,
    voice: SoundVoice,
    desk: Desk,
    told: Receiver<Heard>,
    silence: Receiver<()>,
}

impl Together {
    fn new(settings: &Settings) -> Self {
        let (listening, _) = Listening::new(settings).unwrap();
        let (tell, told) = channel();
        let (silent, silence) = channel();
        let (give, given) = channel();
        let devices = move |events| {
            let desk = Desk::new(events, 2_400, 0.1);
            let _ = give.send(desk.clone());
            desk
        };
        let (mut ears, voice) = start_with(
            devices,
            Models {
                reader: listening.reader(),
                speed: None,
                owner: known(settings),
                mouth: Box::new(Phonon { folder: settings.voice.clone(), speaker: speaker(None) }),
            },
            &[],
            Arc::new(move |heard| drop(tell.send(heard))),
            Arc::new(move |()| silent.send(()).unwrap_or_default()),
        );
        ears.open();
        Self { _ears: ears, voice, desk: given.recv().unwrap(), told, silence }
    }

    /// The eye says these sentences, and somebody beside the loudspeakers talks into them.
    fn interrupt(&mut self, answer: &[&str], speaker: &'static str, text: &str) {
        let sound = Resampler::new(RATE, 48_000).feed(&speak_as(speaker, text));
        answer.iter().for_each(|sentence| self.voice.say(sentence));
        std::thread::sleep(Duration::from_millis(1_500));
        lock(&self.desk.0).person.extend(sound.iter().map(|sample| sample * 0.15));
    }

    /// All has been said, and there has been time to hear it. Gives what was heard.
    fn finish(&self) -> Vec<Heard> {
        self.silence.recv_timeout(Duration::from_secs(20)).expect("it never said that all has been said");
        std::thread::sleep(Duration::from_millis(1_500));
        self.told.try_iter().filter(|heard| !matches!(heard, Heard::Level(_))).collect()
    }
}

/// Nobody has taught it a voice. After six orders it knows whose Eyeline it is, and follows them among others.
#[test]
#[ignore = "needs the models"]
fn finds_out_whose_it_is_from_the_first_orders() {
    let folder = std::env::temp_dir().join(format!("eyeline-first-voice-{}", std::process::id()));
    let settings = Settings { owner: Some(folder.join("my-voice.json")), ..settings() };
    let orders = [
        "Open my notes.",
        "Scroll down a little.",
        "Go to the next tab.",
        "Close the window.",
        "Copy the first line.",
        "Make it a bit louder.",
    ];
    let first = orders.iter().flat_map(|order| [Do::Say(order, 0.5), Do::BeQuiet(1.8)]);
    let then = [
        Do::Other("He never came back to the little house by the river.", 0.5),
        Do::Say("Open the calendar and show me tomorrow.", 0.5),
        Do::Other("And nobody knew where the old man had gone that night.", 0.5),
        Do::BeQuiet(1.8),
    ];
    let (listening, _) = Listening::new(&settings).unwrap();
    let pace = Pace { before_look: 0.0, look: 0.06, read: 0.11, before: 0.2 };
    let followed = listening.follow(&play(&first.chain(then).collect::<Vec<_>>()), pace, |_| true).unwrap();
    let said: Vec<&str> = followed.said.iter().map(|(_, words)| &**words).collect();
    assert!(followed.knew_at.is_some_and(|at| at <= followed.said[5].0 + 0.1), "{said:?}");
    assert!(said.len() == 7 && said[6].to_lowercase().contains("open the calendar and show me tomorrow"), "{said:?}");
    assert!(!said[6].contains("river") && !said[6].contains("night"), "{said:?}");
    // The next start knows them.
    assert!(known(&settings).is_some_and(|(owner, _)| owner.knows()));
    std::fs::remove_dir_all(folder).unwrap();
}

/// While the eye speaks, its owner can interrupt it, and somebody else cannot.
#[test]
#[ignore = "needs the models"]
fn only_its_owner_can_interrupt_it() {
    let (settings, folder) = settings_of("harper");
    let mut all = Together::new(&settings);
    let answer =
        ["I found three pictures of the boat, and the last one is the best.", "The others are a little too dark."];
    all.interrupt(&answer, "easton", "And nobody knew where the old man had gone.");
    let heard = all.finish();
    assert!(heard.is_empty(), "it heard somebody else, or itself: {heard:?}");

    all.interrupt(&answer, "harper", "Wait, open the second one instead.");
    let heard = all.finish();
    std::fs::remove_dir_all(folder).unwrap();
    let said: Vec<&String> = heard
        .iter()
        .filter_map(|it| if let Heard::Said(text) | Heard::Guess(text) = it { Some(text) } else { None })
        .collect();
    assert!(said.len() == 1 && said[0].to_lowercase().ends_with("the second one instead."), "{heard:?}");
}

#[test]
#[ignore = "needs the models"]
fn does_not_hear_itself_but_a_person_who_interrupts_it() {
    let mut all = Together::new(&settings());
    let answer = ["The folder is open now.", "I found three pictures of the boat, and the last one is the best."];
    answer.iter().for_each(|sentence| all.voice.say(sentence));
    let heard = all.finish();
    assert!(heard.is_empty(), "it heard itself: {heard:?}");

    all.interrupt(&answer, speaker(None), "Wait, open the second one instead.");
    let mut words = Vec::new();
    let said = loop {
        match all.told.recv_timeout(Duration::from_secs(10)).expect("it did not hear the person") {
            // As soon as there are some words, the conversation pauses the voice.
            Heard::Words(text) if text.split(' ').count() > 1 && words.is_empty() => {
                all.voice.pause();
                words.push(text);
            }
            Heard::Said(text) => break text,
            _ => {}
        }
    };
    assert!(said.to_lowercase().ends_with("the second one instead."), "{said:?}, first {words:?}");
    assert!(all.silence.try_recv().is_err());

    // It was not for the eye. The voice goes on, and still nobody hears it.
    all.voice.resume();
    let heard = all.finish();
    assert!(heard.is_empty(), "it heard itself after the pause: {heard:?}");
}

/// Somebody spoke, but it was a film.
#[test]
#[ignore = "needs the models"]
fn the_voice_goes_on_in_the_middle_of_the_word() {
    let settings = settings();
    let (listening, _) = Listening::new(&settings).unwrap();
    let (silent, silence) = channel();
    let (give, given) = channel();
    let devices = move |events| {
        let desk = Desk::new(events, 2_400, 0.1);
        let _ = give.send(desk.clone());
        desk
    };
    let mouth = Phonon { folder: settings.voice, speaker: speaker(None) };
    let on_silence = Arc::new(move |()| silent.send(()).unwrap_or_default());
    let (_ears, mut voice) = start_with(devices, models(&listening, mouth), &[], Arc::new(|_| ()), on_silence);
    let desk = given.recv().unwrap();
    let loud = || lock(&desk.0).played.iter().filter(|sample| sample.abs() > 0.01).count();
    voice.say("The green elephant walks over the bridge.");
    let end = Instant::now() + Duration::from_secs(20);
    while loud() < 18_000 {
        assert!(Instant::now() < end, "it says nothing");
        std::thread::sleep(Duration::from_millis(5));
    }
    voice.pause();
    std::thread::sleep(Duration::from_millis(100));
    let before = loud();
    std::thread::sleep(Duration::from_millis(1_000));
    assert_eq!(loud(), before, "it is silent");
    voice.resume();
    silence.recv_timeout(Duration::from_secs(20)).expect("it never said that all has been said");
    assert!(loud() > before);
    let sound: Vec<f32> = lock(&desk.0).played.iter().copied().filter(|sample| *sample != 0.0).collect();
    let heard = listening.reader().read(&Recording { samples: sound, rate: 48_000 }.at_16000()).unwrap();
    assert_eq!(heard, "The green elephant walks over the bridge.".into());
}

/// The microphone hears the loudspeakers as if through a wire, as loud as they are, and before anything is learned about the
/// way between them. Each sentence is the first one ever.
#[test]
#[ignore = "needs the models"]
fn does_not_hear_itself_through_a_wire_from_the_first_sentence_on() {
    let (listening, _) = Listening::new(&settings()).unwrap();
    let mut reader = listening.reader();
    let mut heard = Vec::new();
    for sentence in [
        "That did not work.",
        "It is ready now. I did not find the second file.",
        "Done.",
        "There are twenty five new messages, and the first one is from Anna.",
        "I cannot open that folder. Shall I try the other one?",
        "It's open. What's next?",
        "You have not saved it yet, so I will wait.",
        "The meeting is at half past ten, on the 3rd of March.",
        "I have moved it to the desktop.",
        "Okay.",
        "Eyeline can't see the screen.",
        "Now or later?",
    ] {
        let voice = Recording { samples: speak(sentence), rate: RATE }.at_16000();
        for late in [0.0, 0.01, 0.03, 0.06, 0.12, 0.25] {
            for loudness in [-16.0, -26.0] {
                let wire = Echoing { late, loudness, bent: 0.0, has_walls: false };
                let judgement = judge_echo(&mut *reader, &wire, &voice, sentence, None, true).unwrap();
                if !judgement.words.is_empty() || !judgement.said.is_empty() {
                    heard.push(format!(
                        "{sentence} after {late} s at {loudness} dB: {:?} {:?}",
                        judgement.words, judgement.said
                    ));
                }
            }
        }
    }
    assert!(heard.is_empty(), "it heard itself {} times:\n{}", heard.len(), heard.join("\n"));
}

/// The model writes them as other words when nobody has told it the names.
/// Whoever calls it says its name first, after a silence. And somebody who is called Eileen is not Eyeline.
#[test]
#[ignore = "needs the models"]
fn hears_its_own_name_at_the_beginning_of_a_sentence() {
    let (listening, _) = Listening::new(&Settings { names: vec!["Eyeline".into()], ..settings() }).unwrap();
    let mut reader = listening.reader();
    let mut wrong = Vec::new();
    for who in SPEAKERS {
        for name in ["Eyeline", "Eileen"] {
            for rest in ["who wrote this?", "what time is it?", "can you come over here?"] {
                let samples = [vec![0.0; 12_000], speak_as(who, &format!("{name}, {rest}")), vec![0.0; 4_800]].concat();
                let heard = reader.read(&Recording { samples, rate: RATE }.at_16000()).unwrap().text;
                if !heard.starts_with(name) {
                    wrong.push(format!("{who}: {heard}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

#[test]
#[ignore = "needs the models"]
fn knows_the_names_of_the_apps() {
    let (listening, _) = Listening::new(&Settings { names: vec!["Eyeline".into()], ..settings() }).unwrap();
    let mut reader = listening.reader();
    let sentences = ["Write hello from Eyeline.", "Open Krita.", "Open Inkscape.", "Render the video again."];
    let recordings = sentences.map(|text| Recording { samples: speak(text), rate: RATE }.at_16000());
    let plain = |text: &str| text.to_lowercase().replace('.', "");
    let mut right = || {
        let pairs = sentences.iter().zip(&recordings);
        let heard = pairs.map(|(text, sound)| (plain(text), plain(&reader.read(sound).unwrap().text)));
        heard.collect::<Vec<(String, String)>>()
    };
    let before = right();
    listening.know(&["Krita", "Thunar", "Blender", "Inkscape", "LibreOffice Writer"].map(String::from));
    let after = right();
    println!("{before:?}\n{after:?}");
    assert!(after.iter().all(|(said, heard)| said == heard), "{after:?}");
}

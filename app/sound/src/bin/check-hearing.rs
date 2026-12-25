//! Plays recordings to the ears as if somebody spoke them now, and prints what they make of them. It opens no microphone and
//! plays nothing aloud.
//!
//! ```text
//! check-hearing RUNTIME EARS [--names "ClickUp,After Effects"] [--apps "Krita,Thunar"] FILE.wav...
//!     A line for each file: its name, what was said, how long after the last word all words were known, and how long after it
//!     the sentence was over. RUNTIME is the library of ONNX Runtime, EARS the folder with the model.
//!
//! check-hearing --owner WHO VOICE.json RUNTIME EARS [--names ...] FILE.wav...
//!     The same, but it follows only the owner of this voice. Each sentence comes with the second at which it was over. WHO is
//!     the folder with the network that tells voices apart, and VOICE.json what `check-voice --learn` has written.
//!
//! check-hearing --pace LOOK READ BEFORE WHO VOICE.json RUNTIME EARS FILE.wav...
//!     The same without a clock, as if this computer had another pace: so many seconds for a look at a second of sound, for
//!     reading one, and before each reading. If there is no VOICE.json, it finds out whose Eyeline it is, as if each sentence
//!     were for it, and writes the file.
//!
//! check-hearing --speed RUNTIME EARS
//!     So many seconds this computer needs for a sentence of four seconds, three times. See `speed` for what follows from that.
//!
//! check-hearing --echo RUNTIME EARS VOICE.wav TEXT PERSON.wav
//!     The voice speaks TEXT out of the loudspeakers of made-up rooms while a person says something else.
//!
//! check-hearing --lighten RUNTIME FROM TO
//!     Writes the light form of the model in FROM into TO.
//! ```

use eye_sound::checks::{Echoing, Listening, Pace, Recording, judge_echo};
use eye_sound::{Fault, Settings, lighten, speed, wav};
use std::path::Path;

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let end = match arguments[..] {
        ["--lighten", runtime, from, to] => lighten(runtime.as_ref(), from.as_ref(), to.as_ref()),
        ["--echo", runtime, ears, voice, text, person] => echo(&settings(runtime, ears, ""), voice, text, person),
        ["--owner", who, voice, runtime, ears, "--names", names, ref files @ ..] => {
            follow(&settings(runtime, ears, names), who, voice, files)
        }
        ["--owner", who, voice, runtime, ears, ref files @ ..] => {
            follow(&settings(runtime, ears, ""), who, voice, files)
        }
        ["--speed", runtime, ears] => quickness(&settings(runtime, ears, "")),
        ["--pace", look, read, before, who, voice, runtime, ears, ref files @ ..] => {
            pace([look, read, before], &settings(runtime, ears, "Eyeline"), who, voice, files)
        }
        [runtime, ears, "--names", names, "--apps", apps, ref files @ ..] => {
            hear(&settings(runtime, ears, names), &list(apps), files)
        }
        [runtime, ears, "--names", names, ref files @ ..] => hear(&settings(runtime, ears, names), &[], files),
        [runtime, ears, ref files @ ..] => hear(&settings(runtime, ears, ""), &[], files),
        _ => Err("usage: check-hearing RUNTIME EARS FILE.wav...".into()),
    };
    if let Err(fault) = end {
        eprintln!("check-hearing: {fault}");
        std::process::exit(1);
    }
}

fn settings(runtime: &str, ears: &str, names: &str) -> Settings {
    Settings { runtime: runtime.into(), ears: ears.into(), names: list(names), ..Settings::beside(Path::new("")) }
}

fn list(names: &str) -> Vec<String> {
    names.split(',').filter(|name| !name.is_empty()).map(str::to_owned).collect()
}

fn load(file: &str) -> Result<Recording, Fault> {
    let bytes = std::fs::read(file).map_err(|fault| format!("{file}: {fault}"))?;
    wav::read(&bytes)
}

fn hear(settings: &Settings, apps: &[String], files: &[&str]) -> Result<(), Fault> {
    let (listening, took) = Listening::new(settings)?;
    listening.know(apps);
    println!("ready after {} ms", took.as_millis());
    for file in files {
        let hearing = listening.hear(load(file)?.with_quiet(), 1.0);
        let name = Path::new(file).file_name().unwrap_or_default().to_string_lossy();
        let (known, over) = (hearing.known.as_millis(), hearing.over.as_millis());
        println!("{name}\t{}\t{known:5} ms\t{over:5} ms", hearing.said().join(" | "));
    }
    Ok(())
}

fn follow(settings: &Settings, who: &str, voice: &str, files: &[&str]) -> Result<(), Fault> {
    let settings = Settings { who: who.into(), owner: Some(voice.into()), ..settings.clone() };
    let (listening, _) = Listening::new(&settings)?;
    for file in files {
        println!("{}", Path::new(file).file_name().unwrap_or_default().to_string_lossy());
        let hearing = listening.hear(load(file)?, 1.0);
        for (at, said) in hearing.at.iter().zip(hearing.said()) {
            println!("{:7.1} s  {said}", at.as_secs_f64());
        }
    }
    Ok(())
}

fn pace(pace: [&str; 3], settings: &Settings, who: &str, voice: &str, files: &[&str]) -> Result<(), Fault> {
    let settings = Settings { who: who.into(), owner: Some(voice.into()), ..settings.clone() };
    let [look, read, before] = pace.map(|number| number.parse::<f64>());
    let pace = Pace { look: look?, before_look: 0.0, read: read?, before: before? };
    let (listening, _) = Listening::new(&settings)?;
    for file in files {
        println!("{}", Path::new(file).file_name().unwrap_or_default().to_string_lossy());
        let followed = listening.follow(&load(file)?, pace, |_| true)?;
        followed.said.iter().for_each(|(at, said)| println!("{at:7.1} s  {said}"));
        if let Some(at) = followed.knew_at {
            println!("{at:7.1} s  (now it knows whose Eyeline it is)");
        }
        let ((looks, looked), (readings, read)) = (followed.looks, followed.readings);
        println!("        {looks} looks at {looked:.0} s of sound, {readings} readings of {read:.0} s");
    }
    Ok(())
}

fn quickness(settings: &Settings) -> Result<(), Fault> {
    let (listening, _) = Listening::new(settings)?;
    let mut reader = listening.reader();
    for _ in 0..3 {
        println!("{:.2} s", speed::measure(&mut *reader)?);
    }
    Ok(())
}

fn echo(settings: &Settings, voice: &str, text: &str, person: &str) -> Result<(), Fault> {
    let (listening, _) = Listening::new(settings)?;
    let mut reader = listening.reader();
    let (voice, person) = (load(voice)?.at_16000(), load(person)?.at_16000());
    println!("echo at the microphone, how late, how bent; who speaks beside it: what the ears made of it");
    for (late, loudness, bent) in [
        (0.02, -30.0, 0.0),
        (0.05, -20.0, 1.0),
        (0.12, -30.0, 1.0),
        (0.25, -40.0, 1.0),
        (0.4, -30.0, 1.0),
        (0.05, -10.0, 2.0),
    ] {
        let room = Echoing { late, loudness, bent, has_walls: true };
        let begins = 0.4 * voice.len() as f64 / 16_000.0;
        for person in [None, Some((&*person, begins, -30.0)), Some((&*person, begins, -40.0))] {
            let judgement = judge_echo(&mut *reader, &room, &voice, text, person, true)?;
            let who = person.map_or("nobody".into(), |(_, _, loudness)| format!("a person at {loudness} dB"));
            println!("{loudness} dB, {late} s, {bent}; {who}: {:?}", judgement.said);
        }
    }
    Ok(())
}

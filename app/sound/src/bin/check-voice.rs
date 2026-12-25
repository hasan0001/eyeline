//! Whose voice is it? It opens no microphone and plays nothing.
//!
//! ```text
//! check-voice --lighten RUNTIME ONNX WHO
//!     Writes the folder WHO with the light form of what `round-voice.py` has made of WeSpeaker's file. RUNTIME is the library
//!     of ONNX Runtime.
//!
//! check-voice --learn RUNTIME WHO VOICE.json FILE.wav...
//!     Learns the voice in these recordings.
//!
//! check-voice RUNTIME WHO VOICE.json FILE.wav...
//!     A line for each file: its name, and how much it sounds like that voice, from -1 to 1. The same person is mostly far above
//!     0.3, and others are mostly below.
//! ```

use eye_sound::owner::{KnowsVoice, Owner, learn, speech};
use eye_sound::whose::{Whose, lighten};
use eye_sound::{Fault, wav};
use std::path::Path;

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let end = match arguments[..] {
        ["--lighten", runtime, from, to] => lighten(runtime.as_ref(), from.as_ref(), to.as_ref()),
        ["--learn", runtime, who, voice, ref files @ ..] => learn_from(runtime, who, voice, files),
        [runtime, who, voice, ref files @ ..] => compare(runtime, who, voice, files),
        _ => Err("usage: check-voice RUNTIME WHO VOICE.json FILE.wav...".into()),
    };
    if let Err(fault) = end {
        eprintln!("check-voice: {fault}");
        std::process::exit(1);
    }
}

fn load(file: &str) -> Result<Vec<f32>, Fault> {
    let bytes = std::fs::read(file).map_err(|fault| format!("{file}: {fault}"))?;
    Ok(wav::read(&bytes)?.at_16000())
}

fn learn_from(runtime: &str, who: &str, voice: &str, files: &[&str]) -> Result<(), Fault> {
    let mut whose = Whose::open(runtime.as_ref(), who.as_ref())?;
    let sounds: Vec<Vec<f32>> = files.iter().map(|file| load(file)).collect::<Result<_, _>>()?;
    let learnt = learn(&sounds, |piece| whose.look(piece))?;
    learnt.keep(voice.as_ref())?;
    println!("learnt the voice from {} of {} pieces", learnt.kept, learnt.of);
    Ok(())
}

fn compare(runtime: &str, who: &str, voice: &str, files: &[&str]) -> Result<(), Fault> {
    let mut owner = Owner::find(runtime.as_ref(), who.as_ref(), voice.as_ref()).ok_or("no voice has been learnt")?;
    for file in files {
        let likeness = owner.likeness(&speech(&load(file)?)).ok_or("the model for voices does not work")?;
        println!("{}\t{likeness:.2}", Path::new(file).file_name().unwrap_or_default().to_string_lossy());
    }
    Ok(())
}

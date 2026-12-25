//! The voice of Eyeline. It gives sound back and plays nothing. Eyeline's bar starts it and talks to it like this:
//!
//! ```text
//! eyeline-voice MODEL SPEAKER
//!
//! in    one order in a line: "say 7 The video is ready.", "hush"
//! out   blocks: the number of the order, the number of samples, the samples (24,000 a second). A block without samples
//!       says that the order is done. After "hush" nothing more comes for the orders before it.
//! ```
//!
//! It ends when nobody can give it orders any more, and after a minute without one: it is back in a fifth of a second.
//!
//! `eyeline-voice --file OUT.wav MODEL SPEAKER TEXT` writes a sample and says what it cost.

use eyeline_voice::orders::Orders;
use eyeline_voice::speaker::{self, Speaker};
use eyeline_voice::{Fault, WARM_UP};
use std::io::{self, BufRead, Write};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let end = match arguments[..] {
        ["--file", to, model, speaker, text] => write_sample(to, model, speaker, text),
        [model, speaker] => obey(model, speaker),
        _ => Err("usage: eyeline-voice MODEL SPEAKER".into()),
    };
    if let Err(fault) = end {
        eprintln!("eyeline-voice: {fault}");
        std::process::exit(1);
    }
}

/// Reads orders until there are no more, while another thread carries them out.
fn obey(model: &str, speaker: &str) -> Result<(), Fault> {
    let speaker = Speaker::load(Path::new(model), speaker)?;
    let orders = Arc::new(Orders::default());
    let work = Arc::clone(&orders);
    std::thread::spawn(move || {
        match carry_out(&work, &speaker) {
            Ok(()) => std::process::exit(0),
            // The bar is gone, or the voice is broken. Then the bar takes another one.
            Err(fault) => eprintln!("eyeline-voice: {fault}"),
        }
        std::process::exit(1);
    });
    for line in io::stdin().lock().lines() {
        orders.add(&line?);
    }
    Ok(())
}

/// After so long without an order the memory is worth more to others.
const REST: Duration = Duration::from_secs(60);

fn carry_out(orders: &Orders, speaker: &Speaker) -> Result<(), Fault> {
    let mut out = io::stdout().lock();
    eyeline_voice::carry_out(orders, speaker, REST, |number, samples| Ok(send(&mut out, number, samples)?))
}

fn send(out: &mut impl Write, number: u32, samples: &[f32]) -> io::Result<()> {
    let mut block = Vec::with_capacity(8 + 4 * samples.len());
    block.extend(number.to_le_bytes());
    block.extend((samples.len() as u32).to_le_bytes());
    samples.iter().for_each(|sample| block.extend(sample.to_le_bytes()));
    out.write_all(&block)?;
    out.flush()
}

fn write_sample(to: &str, model: &str, speaker: &str, text: &str) -> Result<(), Fault> {
    let speaker = Speaker::load(Path::new(model), speaker)?;
    speaker.say(WARM_UP, |_| true)?;
    let start = Instant::now();
    let (mut all, mut first) = (Vec::new(), None);
    speaker.say(text, |samples| {
        first.get_or_insert(start.elapsed());
        all.extend_from_slice(samples);
        true
    })?;
    let (seconds, took) = (all.len() as f64 / f64::from(speaker::RATE), start.elapsed());
    println!(
        "first sound after {} ms, {seconds:.1} s of speech in {} ms",
        first.unwrap_or_default().as_millis(),
        took.as_millis()
    );
    ptts::wav::write_wav_file(to, &all, speaker::RATE)?;
    Ok(())
}

//! Whether this computer can run the ears and the voice.
//!
//! Their arithmetic is at its best on processors with AVX2. PCs have had that since about 2013, but some cheap ones lacked it
//! until 2020. Without it they should still work, only slower. Whether they do, only such a computer can tell, and a processor
//! that meets an instruction it does not know ends the program at once. On Windows, Microsoft's C++ runtime does the same when
//! it is older than the library that needs it. So another process tries them first, once for each version of Eyeline, and again
//! at the next starts when they were only slow.
//!
//! How quick the ears are, they find out by themselves: see `eye_sound::speed`.

use crate::captions::time;
use crate::menu::VOICES;
use eye_sound::checks::Listening;
use eye_sound::speed::{self, STARTS};
use eye_sound::{Fault, Settings};
use eyeline_voice::speaker::{RATE, Speaker};
use parts::{Ears, Heard, Tell, Voice};
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// `eyeline-eye --try-sound FOLDER` is that other process.
pub const TRY: &str = "--try-sound";
pub const TOO_WEAK: &str = "This computer's processor is too old for Eyeline to listen and speak. You can still type to it: \
                            click the eye with the right mouse button and choose \"Type instead\".";
/// The usual reason on Windows, and the only one on other systems.
const BROKEN: &str = if cfg!(windows) {
    "Eyeline cannot listen and speak on this computer. Microsoft's Visual C++ Redistributable is too old or missing: get the \
     one for X64 from Microsoft's website, then open Eyeline again. You can also type to it: click the eye with the right mouse \
     button and choose \"Type instead\"."
} else {
    "Eyeline's ears and voice end with an error on this computer. Install Eyeline again. You can also type to it: click the eye \
     with the right mouse button and choose \"Type instead\"."
};
/// What it ends with when the voice is slower than speech, and when something else is wrong, such as a file that is missing.
const MUTE: u8 = 3;
const FAULT: u8 = 4;
/// The models come from the disk for the first time.
const PATIENCE: Duration = Duration::from_secs(90);

/// What a computer cannot do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Trouble {
    /// Neither the ears nor the voice can run, for this reason, which is for the person to read.
    Both(&'static str),
    /// The voice would stop in the middle of its sentences. What it says is only shown.
    Voice,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum End {
    Works,
    Mute,
    Crash,
    /// It had not ended after all that time.
    Never,
    /// Something is in the way that the eye tells by itself, such as a file that is missing.
    Unclear,
}

/// What this computer cannot do. `sound`: the folder with the models. It takes some seconds, on an old computer a minute, but
/// only the first time, and the first three times when it was too slow.
pub fn trouble(sound: &Path, home: &Path) -> Option<Trouble> {
    let has_avx2 = has_avx2();
    if has_avx2 && !cfg!(windows) {
        return None;
    }
    remembered(has_avx2, home, || {
        let program = std::env::current_exe().unwrap_or_default();
        tried(Command::new(program).arg(TRY).arg(sound), PATIENCE)
    })
}

/// Other processors than those of PCs have what it takes.
fn has_avx2() -> bool {
    #[cfg(target_arch = "x86_64")]
    return std::arch::is_x86_feature_detected!("avx2");
    #[cfg(not(target_arch = "x86_64"))]
    true
}

fn reason(has_avx2: bool, end: End) -> Option<Trouble> {
    match end {
        End::Works | End::Unclear => None,
        End::Crash if has_avx2 => Some(Trouble::Both(BROKEN)),
        // A good computer can be busy for a moment.
        End::Mute | End::Never if has_avx2 => None,
        End::Mute => Some(Trouble::Voice),
        End::Crash | End::Never => Some(Trouble::Both(TOO_WEAK)),
    }
}

/// What this version found the last times, or finds now.
fn remembered(has_avx2: bool, home: &Path, find: impl FnOnce() -> End) -> Option<Trouble> {
    const WEAK: Option<Trouble> = Some(Trouble::Both(TOO_WEAK));
    let (file, version) = (home.join("sound-tried"), env!("CARGO_PKG_VERSION"));
    let last = std::fs::read_to_string(&file).unwrap_or_default();
    let last: Vec<&str> = last.split_whitespace().collect();
    let starts = match last[..] {
        [of, "works", _] if of == version => return None,
        [of, found @ ("mute" | "weak"), starts] if of == version && !has_avx2 => {
            let starts = starts.parse().unwrap_or(0);
            if starts >= STARTS {
                return if found == "mute" { Some(Trouble::Voice) } else { WEAK };
            }
            starts
        }
        _ => 0,
    };
    let end = find();
    let trouble = reason(has_avx2, end);
    // The processor stays as it is. Everything else can be better the next time.
    let found = match trouble {
        None if end != End::Unclear => "works",
        Some(Trouble::Voice) => "mute",
        WEAK => "weak",
        _ => return trouble,
    };
    // A crash does not come from much to do.
    let starts = if end == End::Crash { STARTS } else { starts + 1 };
    let _ = std::fs::write(file, format!("{version} {found} {starts}\n"));
    trouble
}

fn tried(command: &mut Command, patience: Duration) -> End {
    let child = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    let Ok(mut child) = child else { return End::Unclear };
    let start = Instant::now();
    while start.elapsed() < patience {
        match child.try_wait() {
            Ok(Some(end)) => {
                return match end.code() {
                    Some(0) => End::Works,
                    Some(code) if code == i32::from(MUTE) => End::Mute,
                    Some(code) if code == i32::from(FAULT) => End::Unclear,
                    // A crash has no code, or one of its own.
                    _ => End::Crash,
                };
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(_) => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    End::Never
}

/// What the other process does: it reads a sentence and says one, for nobody to hear.
pub fn try_here(sound: &Path) -> ExitCode {
    #[cfg(windows)]
    // SAFETY: it only keeps Windows from showing a window about a crash.
    unsafe {
        use windows_sys::Win32::System::Diagnostics::Debug::{SEM_NOGPFAULTERRORBOX, SetErrorMode};
        SetErrorMode(SEM_NOGPFAULTERRORBOX);
    }
    match speaks_in_time(sound) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => MUTE.into(),
        Err(fault) => {
            eprintln!("{fault}");
            FAULT.into()
        }
    }
}

fn speaks_in_time(sound: &Path) -> Result<bool, Fault> {
    let settings = Settings::beside(sound);
    let (listening, _) = Listening::new(&settings)?;
    speed::measure(&mut *listening.reader())?;

    let voice = Speaker::load(&settings.voice, VOICES[0])?;
    let is_quick = || -> Result<bool, Fault> {
        let (start, mut samples) = (Instant::now(), 0);
        voice.say("This is how long a sentence takes.", |piece| {
            samples += piece.len();
            true
        })?;
        Ok(start.elapsed().as_secs_f64() < samples as f64 / f64::from(RATE))
    };
    // At a first start much goes on at once, so a slow answer is not believed the first time.
    Ok(is_quick()? || is_quick()? || is_quick()?)
}

/// Ears that only say why they do not work.
pub struct NoEars(pub Tell<Heard>, pub &'static str);

impl Ears for NoEars {
    fn open(&mut self) {
        (self.0)(Heard::Failed(self.1.into()));
    }
    fn close(&mut self) {}
    fn learn(&mut self, _: &str, _: bool) {}
}

/// A voice without sound. It takes as long as speaking would, so that what it says can be read meanwhile.
pub struct NoVoice {
    silence: Tell<()>,
    reading: Arc<Mutex<Reading>>,
}

struct Reading {
    /// Grows with everything that changes the end.
    turn: u64,
    ends: Instant,
    /// So much was left when it was paused.
    left: Option<Duration>,
}

impl NoVoice {
    pub fn new(silence: Tell<()>) -> NoVoice {
        let reading = Reading { turn: 0, ends: Instant::now(), left: None };
        NoVoice { silence, reading: Arc::new(Mutex::new(reading)) }
    }

    /// Tells when all has been read, if nothing changes until then.
    fn wait(&self) {
        let (turn, ends) = {
            let mut reading = lock(&self.reading);
            reading.turn += 1;
            (reading.turn, reading.ends)
        };
        let (silence, reading) = (self.silence.clone(), self.reading.clone());
        let _ = std::thread::Builder::new().name("reading".into()).spawn(move || {
            std::thread::sleep(ends.saturating_duration_since(Instant::now()));
            if lock(&reading).turn == turn {
                silence(());
            }
        });
    }
}

fn lock(reading: &Mutex<Reading>) -> MutexGuard<'_, Reading> {
    reading.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Voice for NoVoice {
    fn say(&mut self, sentence: &str) {
        {
            let mut reading = lock(&self.reading);
            if let Some(left) = &mut reading.left {
                *left += time(sentence);
                return;
            }
            reading.ends = reading.ends.max(Instant::now()) + time(sentence);
        }
        self.wait();
    }

    fn hush(&mut self) {
        let mut reading = lock(&self.reading);
        *reading = Reading { turn: reading.turn + 1, ends: Instant::now(), left: None };
    }

    fn pause(&mut self) {
        let mut reading = lock(&self.reading);
        let left = reading.ends.saturating_duration_since(Instant::now());
        // When all has been read, there is nothing to pause.
        if reading.left.is_none() && !left.is_zero() {
            (reading.left, reading.turn) = (Some(left), reading.turn + 1);
        }
    }

    fn resume(&mut self) {
        let left = lock(&self.reading).left.take();
        if let Some(left) = left {
            lock(&self.reading).ends = Instant::now() + left;
            self.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::sync::mpsc::channel;

    #[cfg(unix)]
    #[test]
    fn a_crash_is_told_from_a_slow_one_and_from_a_missing_file() {
        let end =
            |line: &str, patience| tried(Command::new("/bin/sh").args(["-c", line]), Duration::from_millis(patience));
        assert_eq!(end("exit 0", 9_000), End::Works);
        assert_eq!(end("exit 3", 9_000), End::Mute);
        assert_eq!(end("exit 4", 9_000), End::Unclear);
        assert_eq!(end("kill -ILL $$", 9_000), End::Crash, "it does not know the instruction");
        assert_eq!(end("exit 134", 9_000), End::Crash);
        assert_eq!(tried(&mut Command::new("/nowhere/at/all"), Duration::from_secs(5)), End::Unclear);
        let start = Instant::now();
        assert_eq!(end("sleep 30", 200), End::Never);
        assert!(start.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn says_what_is_wrong_and_tries_each_version_once() {
        let home = std::env::temp_dir().join(format!("eyeline-strength-{}", std::process::id()));
        std::fs::create_dir_all(&home).expect("a folder");
        let times = Cell::new(0);
        let ask = |has_avx2, end| {
            let trouble = remembered(has_avx2, &home, || {
                times.set(times.get() + 1);
                end
            });
            (trouble, times.get())
        };
        // What the person can put right is looked at again.
        let (broken, weak) = (Some(Trouble::Both(BROKEN)), Some(Trouble::Both(TOO_WEAK)));
        assert_eq!(ask(true, End::Crash), (broken, 1));
        assert_eq!(ask(true, End::Unclear), (None, 2), "the eye says it");
        assert_eq!(ask(true, End::Mute), (None, 3), "it was only busy");
        assert_eq!(ask(true, End::Crash), (None, 3), "it has worked before");
        // An older version was tried.
        let again = || std::fs::write(home.join("sound-tried"), "0.0.1 works\n").expect("a file");
        again();
        assert_eq!(ask(false, End::Crash), (weak, 4));
        assert_eq!(ask(false, End::Works), (weak, 4));
        // Now with another processor.
        assert_eq!(ask(true, End::Works), (None, 5));
        again();
        // It may only have been busy, so it is believed after three starts.
        let mute = Some(Trouble::Voice);
        assert_eq!(ask(false, End::Mute), (mute, 6));
        assert_eq!(ask(false, End::Never), (weak, 7));
        assert_eq!(ask(false, End::Mute), (mute, 8));
        assert_eq!(ask(false, End::Works), (mute, 8));
        again();
        assert_eq!(ask(false, End::Never), (weak, 9));
        assert_eq!(ask(false, End::Works), (None, 10), "now it had nothing else to do");
        assert_eq!(ask(false, End::Never), (None, 10));
        assert_eq!((reason(false, End::Never), reason(true, End::Never)), (weak, None));
        std::fs::remove_dir_all(home).expect("it goes");
    }

    #[test]
    fn a_folder_without_models_is_not_the_fault_of_the_processor() {
        assert!(speaks_in_time(Path::new("/nowhere/at/all")).is_err());
    }

    #[test]
    fn a_voice_without_sound_leaves_time_to_read() {
        let (send, silence) = channel();
        let send = Mutex::new(send);
        let on_silence: Tell<()> = Arc::new(move |()| {
            let _ = send.lock().expect("a line").send(Instant::now());
        });
        let mut voice = NoVoice::new(on_silence);
        let takes = |from: Instant, to: Instant, text: &str| {
            let (took, reads) = (to - from, time(text));
            assert!(took >= reads && took < reads + Duration::from_secs(2), "{took:?} for {text}");
        };
        let soon = Duration::from_secs(5);
        let start = Instant::now();
        voice.say("It is ten.");
        voice.say("Past nine.");
        takes(start, silence.recv_timeout(soon).expect("the end"), "It is ten.Past nine.");
        assert!(silence.try_recv().is_err(), "once for both");

        // Too late: nothing is left that could go on.
        voice.pause();
        let start = Instant::now();
        voice.say("Done.");
        takes(start, silence.recv_timeout(soon).expect("the end"), "Done.");

        voice.say("It is ten.");
        voice.hush();
        voice.say("It is nine.");
        voice.pause();
        assert!(silence.recv_timeout(Duration::from_millis(900)).is_err(), "neither after a hush nor in a pause");
        voice.resume();
        silence.recv_timeout(soon).expect("it goes on");
        assert!(silence.try_recv().is_err());
    }
}

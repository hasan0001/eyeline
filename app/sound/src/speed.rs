//! How long this computer needs to read a sentence. It is measured at the first start of each version, and kept in a file. A
//! computer that seems slow is measured again at the next starts, because it may only have been busy.

use crate::words::{Fault, Reader};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// A computer that needs longer than this for a sentence of four seconds reads only in the pauses, and shows no words before.
pub const SLOW: f64 = 1.5;
/// One that needs longer than this is not quick enough to listen at all.
pub const TOO_SLOW: f64 = 4.0;
/// So many samples have four seconds.
const SENTENCE: usize = 64_000;
/// At the first start much goes on at once. So a slow answer is asked for again, so often, and after so much rest.
const TRIES: usize = 3;
pub const REST: Duration = Duration::from_secs(5);
/// It can also be busy for a whole start. After so many of them it is believed that a computer is slow.
pub const STARTS: usize = 3;

/// So many seconds for a sentence of four seconds. The model has to be in memory for that, or is brought there first.
pub fn measure(reader: &mut dyn Reader) -> Result<f64, Fault> {
    reader.get_ready()?;
    // As loud and as uneven as speech. It has no words, but they take hardly any time.
    let sound: Vec<f32> = (0..SENTENCE)
        .map(|i| {
            let second = i as f32 / 16_000.0;
            let syllable = (second * 4.0 * std::f32::consts::TAU).sin().max(0.0);
            syllable * (second * 140.0 * std::f32::consts::TAU).sin().signum() * 0.1
        })
        .collect();
    let start = Instant::now();
    reader.read(&sound)?;
    Ok(start.elapsed().as_secs_f64())
}

/// The best that the starts of this version have measured, and how many they were.
pub fn kept(place: &Path) -> Option<(f64, usize)> {
    let text = std::fs::read_to_string(place).ok()?;
    let mut words = text.split_whitespace();
    words.next().filter(|version| *version == env!("CARGO_PKG_VERSION"))?;
    Some((words.next()?.parse().ok()?, words.next()?.parse().ok()?))
}

/// What to go by at first, and what is still to be measured for being sure.
pub fn open(place: PathBuf) -> (Option<f64>, Option<Trial>) {
    match kept(&place) {
        None => (None, Some(Trial { place, best: f64::INFINITY, starts: 0, tries: 0 })),
        // Nobody is told that it is too slow before that has been measured again.
        Some((best, starts)) if best > SLOW && starts < STARTS => {
            (Some(best.min(TOO_SLOW)), Some(Trial { place, best, starts, tries: 0 }))
        }
        Some((best, _)) => (Some(best), None),
    }
}

/// Measures until it is sure, whenever there is nothing else to do.
pub struct Trial {
    place: PathBuf,
    best: f64,
    /// So many starts have measured before this one.
    starts: usize,
    tries: usize,
}

impl Trial {
    /// When the next try is due.
    pub fn rest(&self) -> Duration {
        if self.tries == 0 { Duration::ZERO } else { REST }
    }

    /// One try. Gives the best of all when no more are needed, and keeps it.
    pub fn go_on(&mut self, reader: &mut dyn Reader) -> Result<Option<f64>, Fault> {
        self.best = self.best.min(measure(reader)?);
        self.tries += 1;
        if self.best > SLOW && self.tries < TRIES {
            return Ok(None);
        }
        // Without a place for it, it is measured again at the next start.
        if let Some(folder) = self.place.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        let all = format!("{} {:.2} {}\n", env!("CARGO_PKG_VERSION"), self.best, self.starts + 1);
        let _ = std::fs::write(&self.place, all);
        Ok(Some(self.best))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::Reading;

    /// Needs these times for its readings, in hundredths of a second.
    struct Slow(Vec<u64>);

    impl Reader for Slow {
        fn get_ready(&mut self) -> Result<(), Fault> {
            Ok(())
        }

        fn read(&mut self, samples: &[f32]) -> Result<Reading, Fault> {
            assert_eq!(samples.len(), 4 * 16_000);
            std::thread::sleep(Duration::from_millis(self.0.remove(0) * 10));
            Ok(Reading::default())
        }
    }

    #[test]
    fn is_measured_once_for_each_version() {
        let folder = std::env::temp_dir().join(format!("eyeline-speed-{}", std::process::id()));
        let place = folder.join("speed");
        let (first, trial) = open(place.clone());
        assert_eq!(first, None);
        let seconds = trial.unwrap().go_on(&mut Slow(vec![2])).unwrap().unwrap();
        assert!((0.02..1.0).contains(&seconds), "{seconds}");
        let (next, trial) = open(place.clone());
        assert!((next.unwrap() - seconds).abs() < 0.01 && trial.is_none());
        for other in ["0.0.1 0.30 1\n", "nonsense", ""] {
            std::fs::write(&place, other).unwrap();
            let (first, trial) = open(place.clone());
            assert!(first.is_none() && trial.is_some(), "{other:?} is not from this version");
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Something else, such as an update of Windows, may have needed the whole computer.
    #[test]
    fn a_slow_start_is_only_believed_after_two_more() {
        let place = std::env::temp_dir().join(format!("eyeline-speed-starts-{}", std::process::id()));
        let keep = |seconds: f64, starts| {
            std::fs::write(&place, format!("{} {seconds:.2} {starts}\n", env!("CARGO_PKG_VERSION"))).unwrap();
        };
        for starts in 1..STARTS {
            keep(9.0, starts);
            let (first, trial) = open(place.clone());
            assert_eq!(first, Some(TOO_SLOW), "it reads in the pauses until it knows more");
            let mut trial = trial.unwrap();
            // Still busy: the best of all starts counts, and one more start has measured.
            (trial.best, trial.tries) = (1.52, TRIES - 1);
            assert_eq!(trial.go_on(&mut Slow(vec![156])).unwrap(), Some(1.52));
            assert_eq!(kept(&place), Some((1.52, starts + 1)));
        }
        keep(9.0, STARTS);
        let (first, trial) = open(place.clone());
        assert!(first == Some(9.0) && trial.is_none(), "it was slow every time");
        // This time it had nothing else to do.
        keep(9.0, 1);
        assert!(open(place.clone()).1.unwrap().go_on(&mut Slow(vec![2])).unwrap().unwrap() < 1.0);
        let (first, trial) = open(place.clone());
        assert!(first.unwrap() < 1.0 && trial.is_none());
        std::fs::remove_file(place).unwrap();
    }

    /// At the first start other things go on too.
    #[test]
    fn a_slow_try_is_not_believed_at_once() {
        let place = std::env::temp_dir().join(format!("eyeline-speed-again-{}", std::process::id()));
        let (mut trial, mut reader) = (open(place.clone()).1.unwrap(), Slow(vec![155, 1]));
        assert_eq!(trial.rest(), Duration::ZERO);
        assert_eq!(trial.go_on(&mut reader).unwrap(), None);
        assert_eq!(trial.rest(), REST);
        assert!(trial.go_on(&mut reader).unwrap().unwrap() < 1.0);
        std::fs::remove_file(place).unwrap();
    }
}

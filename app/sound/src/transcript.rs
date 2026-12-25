use crate::parakeet::LONGEST;
use crate::slicer::{Piece, RATE, SIZE};
use crate::words::Reading;
use std::ops::Range;

/// The words of one turn. The whole turn is read again each time, so a word can still become better with those after it. It
/// says what is to be read next, and somebody else reads it.
#[derive(Default)]
pub struct Transcript {
    pub text: String,
    /// `text` is so short and unclear that it can be a noise.
    pub is_unsure: bool,
    /// All words before the last `flush` are in `text`.
    pub is_caught_up: bool,
    /// What was said before `sound`, and stays as it is.
    before: String,
    sound: Vec<f32>,
    loudness: Vec<f32>,
    /// Of each piece in it.
    numbers: Vec<u64>,
    /// So much of `sound` has been read, and has to be read.
    read: usize,
    wanted: usize,
    /// So much of it was there at the last `flush`.
    spoken: Option<usize>,
    /// So much of it is being read now, and whether it is the part before a cut.
    reading: Option<(usize, bool)>,
    /// That is no longer what has to be read.
    is_stale: bool,
    /// New words come after so much new sound.
    step: usize,
    /// This computer is slow. It is read only in the pauses, and when it becomes too long for the model.
    is_patient: bool,
}

/// New words while somebody speaks, this often: 0.6 seconds. On a slow computer they come less often, or the last ones would
/// have to wait for them.
const STEP: usize = 9_600;
const REST: f64 = 3.0;
/// A part this long is not heard again after a breath, and none can be longer than the model takes.
const LONG: usize = 144_000;
const TOO_LONG: usize = LONGEST - 9_600;

impl Transcript {
    pub fn new(is_patient: bool) -> Self {
        Self { is_patient, ..Self::default() }
    }

    pub fn add(&mut self, piece: &Piece) {
        self.sound.extend_from_slice(&piece.samples);
        self.loudness.push(piece.loudness);
        self.numbers.push(piece.number);
        let is_due = if self.is_patient {
            self.sound.len() > TOO_LONG
        } else {
            self.sound.len() - self.read >= self.step.max(STEP)
        };
        if is_due {
            self.wanted = self.sound.len();
        }
    }

    /// Before the piece with this number it was somebody else.
    pub fn begin(&mut self, from: u64) {
        let count = self.numbers.partition_point(|number| *number < from) * SIZE;
        if count == 0 || count >= self.sound.len() || !self.before.is_empty() {
            return;
        }
        self.leave_out(count);
        // What is being read now has their words in it.
        self.is_stale = self.reading.is_some();
        self.wanted = self.sound.len();
        self.is_caught_up = false;
    }

    /// From the piece with this number on it was somebody else.
    pub fn cut(&mut self, from: u64) {
        let pieces = self.numbers.partition_point(|number| *number < from);
        let keep = pieces * SIZE;
        if keep == 0 || keep >= self.sound.len() {
            return;
        }
        self.sound.truncate(keep);
        self.loudness.truncate(pieces);
        self.numbers.truncate(pieces);
        // Its words may have been read already.
        if self.read > keep {
            self.read = 0;
        }
        self.spoken = self.spoken.map(|spoken| spoken.min(keep));
        self.wanted = keep;
    }

    /// Asks for the words of a sentence that has paused. It stays open for what follows.
    pub fn flush(&mut self) {
        self.is_caught_up = false;
        self.spoken = Some(self.sound.len());
        self.wanted = self.sound.len();
    }

    /// The turn is over. `is_done` tells when `text` is all of it.
    pub fn finish(&mut self) {
        self.wanted = self.sound.len();
    }

    pub fn is_done(&self) -> bool {
        self.reading.is_none() && self.read >= self.wanted
    }

    /// The sound that has to be read now, if any. Its words belong into `take`, and until then there is no more.
    pub fn next(&mut self) -> Option<Vec<f32>> {
        if self.is_done() || self.reading.is_some() {
            return None;
        }
        let is_cut = self.sound.len() > TOO_LONG;
        let count = if is_cut { self.quietest() } else { self.sound.len() };
        self.reading = Some((count, is_cut));
        Some(self.sound[..count].to_vec())
    }

    /// `seconds` is how long the reading has taken.
    pub fn take(&mut self, reading: &Reading, seconds: f64) {
        self.step = (seconds * REST * f64::from(RATE)) as usize;
        let Some((count, is_cut)) = self.reading.take() else { return };
        if std::mem::take(&mut self.is_stale) {
            return;
        }
        // Somebody else has been cut off meanwhile.
        if count > self.sound.len() {
            return;
        }
        self.is_unsure = reading.is_unsure && self.before.is_empty();
        self.text =
            [&*self.before, &*reading.text].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ");
        self.read = count;
        if self.spoken.is_some_and(|spoken| count >= spoken) {
            self.is_caught_up = true;
        }
        if is_cut || (self.spoken == Some(count) && count > LONG) {
            self.forget(count);
        }
    }

    /// The last reading came to nothing. What is there has to do.
    pub fn give_up(&mut self) {
        if std::mem::take(&mut self.is_stale) {
            self.reading = None;
            return;
        }
        (self.reading, self.read, self.wanted) = (None, self.sound.len(), 0);
        self.is_caught_up = true;
    }

    /// The best place to cut in the last four seconds of what the model can take.
    fn quietest(&self) -> usize {
        let last = TOO_LONG / SIZE;
        let places: Range<usize> = last - 80..last;
        places.min_by(|a, b| self.loudness[*a].total_cmp(&self.loudness[*b])).unwrap_or(last) * SIZE
    }

    fn forget(&mut self, count: usize) {
        self.before.clone_from(&self.text);
        self.leave_out(count);
    }

    fn leave_out(&mut self, count: usize) {
        self.sound.drain(..count);
        self.loudness.drain(..count / SIZE);
        self.numbers.drain(..count / SIZE);
        self.read = 0;
        self.wanted = self.wanted.saturating_sub(count);
        self.spoken = self.spoken.map(|spoken| spoken.saturating_sub(count));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(number: usize, loudness: f32) -> Piece {
        Piece { samples: vec![0.1; SIZE], loudness, near: loudness, number: number as u64 }
    }

    fn heard(pieces: usize, loudness: f32) -> Transcript {
        let mut transcript = Transcript::default();
        (0..pieces).for_each(|number| transcript.add(&piece(number, loudness)));
        transcript
    }

    #[test]
    fn somebody_else_is_cut_off_and_the_rest_is_read_again() {
        let mut transcript = heard(20, -20.0);
        let sound = transcript.next().unwrap();
        // Meanwhile somebody else has gone on.
        (20..35).for_each(|number| transcript.add(&piece(number, -30.0)));
        transcript.cut(23);
        transcript.take(&"open the".into(), 0.1);
        assert!(sound.len() < 23 * SIZE && !transcript.is_done());
        assert_eq!(transcript.next().unwrap().len(), 23 * SIZE);
        transcript.take(&"open the folder".into(), 0.1);
        assert!(transcript.is_done() && transcript.text == "open the folder");
    }

    #[test]
    fn whoever_spoke_before_is_left_out_and_the_rest_is_read_again() {
        let mut transcript = heard(40, -20.0);
        assert_eq!(transcript.next().unwrap().len(), 40 * SIZE);
        (40..70).for_each(|number| transcript.add(&piece(number, -20.0)));
        transcript.begin(25);
        transcript.take(&"he never came back open the".into(), 0.1);
        assert!(transcript.text.is_empty() && !transcript.is_done(), "that was read before it was known");
        transcript.flush();
        assert_eq!(transcript.next().unwrap().len(), 45 * SIZE);
        transcript.take(&"open the folder".into(), 0.1);
        assert!(transcript.is_done() && transcript.is_caught_up && transcript.text == "open the folder");
    }

    #[test]
    fn a_reading_that_fails_when_it_no_longer_counts_loses_nothing() {
        let mut transcript = heard(40, -20.0);
        assert!(transcript.next().is_some());
        transcript.begin(25);
        transcript.give_up();
        assert_eq!(transcript.next().expect("the rest").len(), 15 * SIZE);
        transcript.take(&"open the folder".into(), 0.1);
        assert!(transcript.is_done() && transcript.text == "open the folder");
    }

    #[test]
    fn a_slow_computer_reads_only_in_the_pauses() {
        let mut transcript = Transcript::new(true);
        let speak = |transcript: &mut Transcript, pieces: usize| {
            (0..pieces).for_each(|number| transcript.add(&piece(number, -20.0)));
        };
        speak(&mut transcript, 100);
        assert!(transcript.next().is_none());
        transcript.flush();
        assert_eq!(transcript.next().unwrap().len(), 100 * SIZE);
        transcript.take(&"open the folder".into(), 2.0);
        speak(&mut transcript, 40);
        assert!(transcript.next().is_none());
        transcript.finish();
        assert_eq!(transcript.next().unwrap().len(), 140 * SIZE);
        transcript.take(&"open the folder and close it".into(), 2.0);
        // Somebody who never pauses is read when the model can take no more.
        speak(&mut transcript, TOO_LONG / SIZE);
        assert!(transcript.next().is_some());
    }

    #[test]
    fn only_a_short_sentence_can_be_a_guess() {
        let guess = Reading { text: "please".into(), is_unsure: true };
        let mut transcript = heard(10, -20.0);
        transcript.flush();
        transcript.next().unwrap();
        transcript.take(&guess, 0.1);
        assert!(transcript.is_unsure);
        // The end of a long one is read alone, but it belongs to all of it.
        let mut transcript = heard(TOO_LONG / SIZE + 5, -20.0);
        transcript.next().unwrap();
        transcript.take(&"open the folder".into(), 0.1);
        transcript.flush();
        transcript.next().unwrap();
        transcript.take(&guess, 0.1);
        assert!(transcript.text == "open the folder please" && !transcript.is_unsure);
    }

    #[test]
    fn words_of_what_has_been_cut_off_are_not_believed() {
        let mut transcript = heard(30, -20.0);
        assert_eq!(transcript.next().unwrap().len(), 30 * SIZE);
        transcript.cut(20);
        transcript.take(&"open the folder and nobody knew".into(), 0.1);
        assert!(transcript.text.is_empty());
        assert_eq!(transcript.next().unwrap().len(), 20 * SIZE);
    }
}

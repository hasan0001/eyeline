use crate::slicer::{Piece, SIZE};
use sonora_aec3::block::Block;
use sonora_aec3::block_processor::BlockProcessor;
use sonora_aec3::config::EchoCanceller3Config;
use std::collections::VecDeque;

/// Takes the voice out of what the microphone hears: it knows what the loudspeakers play, and learns how the room gives it back.
/// Everything has 16,000 samples a second.
pub struct Echo {
    canceller: BlockProcessor,
    /// What the loudspeakers got, and the microphone has not been compared with.
    played: VecDeque<f32>,
    /// What the microphone heard, less than a block.
    heard: Vec<f32>,
    /// What is clean already, in two ways.
    clean: VecDeque<f32>,
    gentle: VecDeque<f32>,
    /// The smallest number of samples that waited in `played` for the last blocks, and how many blocks those were.
    least: usize,
    blocks: usize,
    /// How loud the echo is at the most now, and the room without anything, in decibels.
    echo: f32,
    room: f32,
    /// For so many pieces the loudspeakers have been silent, and so many had sound in them since the beginning.
    silent: usize,
    learned: usize,
}

const BLOCK: usize = 64;
/// Sound must be here before its echo is. When more than this waits all the time, 30 ms, it comes too late, and what is more
/// than enough is left out. Without anything that waits there would be holes in it.
const TOO_MUCH: usize = 480;
const ENOUGH: usize = 240;
/// So many blocks are watched for that: a second.
const WATCH: usize = 250;
/// It learns this much of the way through the room: 0.12 seconds, more than the usual, because rooms are not studios.
const ROOM: usize = 30;
/// What is left of the echo is at least so many decibels quieter than the echo was. A person has to be louder than that.
const BELOW: f32 = 18.0;
/// Until it has heard the voice for two seconds it does not know the way through the room, and more is left.
const AT_FIRST: f32 = 6.0;
const LEARNS: usize = 40;
/// The canceller counts in whole numbers of 16 bits.
const SCALE: f32 = 32_768.0;

impl Default for Echo {
    fn default() -> Self {
        let mut config = EchoCanceller3Config::default();
        config.filter.export_linear_aec_output = true;
        config.filter.refined.length_blocks = ROOM;
        config.filter.refined_initial.length_blocks = ROOM;
        config.filter.coarse.length_blocks = ROOM;
        config.filter.coarse_initial.length_blocks = ROOM;
        Self {
            canceller: BlockProcessor::new(&config, 16_000, 1, 1),
            played: VecDeque::new(),
            heard: Vec::new(),
            clean: [0.0; BLOCK].into(),
            gentle: [0.0; BLOCK].into(),
            least: usize::MAX,
            blocks: 0,
            echo: -100.0,
            room: -100.0,
            silent: usize::MAX,
            learned: 0,
        }
    }
}

impl Echo {
    /// The loudspeakers got this.
    pub fn play(&mut self, samples: &[f32]) {
        self.played.extend(samples);
    }

    /// Gives back what the microphone heard, without what the loudspeakers played.
    ///
    /// The canceller has two answers. One has nearly nothing of the voice in it, but also holes in what the person says at the
    /// same time: it tells how loud the person is. The other leaves the person whole and a little of the voice: the reader gets
    /// that one, and `OwnVoice` knows the words that are still in it.
    pub fn clean(&mut self, piece: &Piece) -> Piece {
        self.heard.extend_from_slice(&piece.samples);
        let (mut block, mut gentle) = (Block::new(1, 1), Block::new(1, 1));
        let whole = self.heard.len() / BLOCK * BLOCK;
        let mut is_silent = true;
        for heard in self.heard[..whole].chunks(BLOCK) {
            self.least = self.least.min(self.played.len());
            for sample in block.view_mut(0, 0) {
                *sample = self.played.pop_front().unwrap_or(0.0) * SCALE;
                is_silent &= sample.abs() < 30.0;
            }
            self.canceller.buffer_render(&block);
            for (to, sample) in block.view_mut(0, 0).iter_mut().zip(heard) {
                *to = sample * SCALE;
            }
            let is_too_loud = heard.iter().any(|sample| sample.abs() > 0.99);
            self.canceller.process_capture(false, is_too_loud, Some(&mut gentle), &mut block);
            self.clean.extend(block.view(0, 0).iter().map(|sample| sample / SCALE));
            self.gentle.extend(gentle.view(0, 0).iter().map(|sample| sample / SCALE));
            self.blocks += 1;
            if self.blocks == WATCH {
                if self.least > TOO_MUCH {
                    self.played.drain(..self.least - ENOUGH);
                }
                (self.least, self.blocks) = (usize::MAX, 0);
            }
        }
        self.heard.drain(..whole);
        let clean = Piece::new(self.clean.drain(..SIZE).collect());
        let gentle = Piece::new(self.gentle.drain(..SIZE).collect());
        self.silent = if is_silent { self.silent.saturating_add(1) } else { 0 };
        self.learned += usize::from(!is_silent);
        self.echo = (self.echo - 2.0).max(piece.loudness);
        self.room = (self.room + 0.15).min(clean.loudness).max(-90.0);
        let is_echo =
            self.silent < 12 && clean.loudness < self.echo - if self.learned < LEARNS { AT_FIRST } else { BELOW };
        Piece { loudness: if is_echo { self.room } else { clean.loudness }, ..gentle }
    }

    /// For so many seconds the loudspeakers have been silent.
    pub fn since_sound(&self) -> f64 {
        if self.silent == usize::MAX { f64::INFINITY } else { self.silent as f64 * Piece::SECONDS }
    }

    /// The loudspeakers are silent and will be for a while. What it has learned about the room stays.
    pub fn pause(&mut self) {
        self.played.clear();
        (self.least, self.blocks) = (usize::MAX, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Noise that comes and goes like syllables, a little different for every `seed`.
    fn babble(seed: u32, seconds: usize, loudness: f32) -> Vec<f32> {
        let mut state = seed;
        let mut low = 0.0;
        (0..seconds * 16_000)
            .map(|i| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                low += 0.3 * ((state >> 8) as f32 / 8_388_608.0 - 1.0 - low);
                let syllable =
                    (i as f32 / 16_000.0 * (3.0 + seed as f32 * 0.37) * std::f32::consts::TAU).sin().max(0.0);
                low * syllable * loudness
            })
            .collect()
    }

    /// The loudness that the ears get, piece by piece, while the voice speaks and comes back 40 ms later, much quieter.
    fn hear(voice: &[f32], person: &[f32], echo: &mut Echo) -> Vec<f32> {
        let pieces = voice.chunks(SIZE).zip(person.chunks(SIZE)).enumerate();
        pieces
            .map(|(i, (played, person))| {
                echo.play(played);
                let echoed = |k: usize| if i * SIZE + k < 640 { 0.0 } else { voice[i * SIZE + k - 640] * 0.1 };
                let noise = |k: usize| if k.is_multiple_of(2) { 0.0004 } else { -0.0004 };
                let mixed = person.iter().enumerate().map(|(k, sample)| sample + echoed(k) + noise(k)).collect();
                echo.clean(&Piece::new(mixed)).loudness
            })
            .collect()
    }

    fn loud(pieces: &[f32]) -> usize {
        pieces.iter().filter(|loudness| **loudness > -55.0).count()
    }

    #[test]
    fn the_voice_is_hardly_heard_and_a_person_beside_it_is() {
        let voice = babble(1, 8, 0.8);
        let mut echo = Echo::default();
        let alone = hear(&voice, &vec![0.0; voice.len()], &mut echo);
        // Without the canceller nearly half of the pieces are loud.
        assert!(loud(&alone[20..]) < 5, "{}", loud(&alone[20..]));
        assert!(echo.since_sound() < 0.3);
        let both = hear(&voice, &babble(2, 8, 0.15), &mut echo);
        assert!(loud(&both) > 40, "{}", loud(&both));
    }

    /// It was paused in the middle of a word, and the loudspeakers ran on with silence.
    #[test]
    fn the_voice_is_hardly_heard_after_a_pause_either() {
        let (voice, pause) = (babble(1, 8, 0.8), vec![0.0; 5 * 16_000]);
        let mut echo = Echo::default();
        hear(&voice, &vec![0.0; voice.len()], &mut echo);
        hear(&pause, &pause, &mut echo);
        assert!(echo.since_sound() > 4.0, "what is said now is the person's");
        let after = hear(&voice, &vec![0.0; voice.len()], &mut echo);
        assert!(loud(&after) < 5, "{}", loud(&after));
    }

    #[test]
    fn leaves_a_person_alone_when_the_loudspeakers_are_silent() {
        let person = babble(2, 4, 0.15);
        let mut echo = Echo::default();
        let through = hear(&vec![0.0; person.len()], &person, &mut echo);
        let before: Vec<f32> = person.chunks(SIZE).map(|piece| Piece::new(piece.to_vec()).loudness).collect();
        assert!(loud(&through) + 3 >= loud(&before) && loud(&before) > 20);
        assert!(echo.since_sound() > 1.0);
    }
}

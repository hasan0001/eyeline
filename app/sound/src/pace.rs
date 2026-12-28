/// Somebody who speaks another language than their own, or thinks while they speak, pauses longer. It learns that from the
/// pauses after which they went on.
#[derive(Clone, Debug, Default)]
pub struct Pace {
    pauses: Vec<f64>,
}

/// So many of the last pauses count, and from so many on.
const REMEMBERED: usize = 30;
const ENOUGH: usize = 5;
/// Nobody has to wait longer than this.
const LONGEST: f64 = 2.8;

impl Pace {
    pub fn goes_on_after(&mut self, pause: f64) {
        if (0.25..4.0).contains(&pause) {
            self.pauses.push(pause);
            self.pauses.drain(..self.pauses.len().saturating_sub(REMEMBERED));
        }
    }

    /// As long as nine of ten of their pauses, but never shorter than for anybody, and at most `most` times as long. A single long one
    /// says nothing, also when it knows only a few.
    pub fn patience(&self, usual: f64, most: f64) -> f64 {
        if self.pauses.len() < ENOUGH {
            return usual;
        }
        let mut pauses = self.pauses.clone();
        pauses.sort_by(f64::total_cmp);
        let long = pauses[(pauses.len() * 9 / 10).min(pauses.len() - 2)] + 0.15;
        long.min(usual * most).max(usual).min(LONGEST)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_longer_for_somebody_who_pauses_longer() {
        let mut pace = Pace::default();
        (0..4).for_each(|_| pace.goes_on_after(0.8));
        assert_eq!(pace.patience(0.6, 1.7), 0.6, "four are too few");
        pace.goes_on_after(0.8);
        assert!((pace.patience(0.6, 1.7) - 0.95).abs() < 0.001);
        assert_eq!(pace.patience(1.2, 1.7), 1.2, "never less than for anybody");
        (0..30).for_each(|_| pace.goes_on_after(3.0));
        assert!((pace.patience(0.6, 1.7) - 1.02).abs() < 0.001 && pace.patience(2.2, 1.7) == LONGEST);
        // A breath and a rest say nothing. Neither does one long pause among many.
        let mut pace = Pace::default();
        [0.1, 5.0].repeat(20).into_iter().for_each(|pause| pace.goes_on_after(pause));
        assert_eq!(pace.patience(0.6, 1.7), 0.6);
        (0..29).for_each(|_| pace.goes_on_after(0.3));
        pace.goes_on_after(3.0);
        assert_eq!(pace.patience(0.6, 1.7), 0.6);
    }
    #[test]
    fn one_long_pause_among_a_few_says_nothing() {
        let mut pace = Pace::default();
        [0.3, 1.9, 0.4, 0.5, 0.3, 0.4].into_iter().for_each(|pause| pace.goes_on_after(pause));
        assert_eq!(pace.patience(1.2, 1.7), 1.2);
        pace.goes_on_after(1.9);
        assert!((pace.patience(1.2, 1.7) - 2.04).abs() < 0.001);
    }
}

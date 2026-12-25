//! What the person means among the things that can be clicked, when their eyes are only roughly known.

/// One of the things: its number in the list, and where it is on the screen: left, top, width and height, in any one unit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    pub id: u64,
    pub frame: [f64; 4],
}

#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    Nothing,
    One(Target),
    /// These could be meant, the likeliest first.
    Several(Vec<Target>),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Aim {
    chosen: Option<Target>,
}

/// So many are shown to choose from.
const MOST: usize = 6;

impl Aim {
    /// The one that is marked.
    pub fn chosen(&self) -> Option<Target> {
        self.chosen
    }

    /// Which one to mark. It stays with the last one until another is clearly nearer, so that the mark does not jump between two.
    /// `place` is in the unit of the frames, and so is `reach`: how far beside it usually is.
    pub fn look(&mut self, place: [f64; 2], targets: &[Target], reach: f64) -> Option<Target> {
        let near = near(place, targets, reach);
        let kept = near.iter().find(|(target, _)| self.chosen.is_some_and(|chosen| chosen.id == target.id));
        self.chosen = match (near.first(), kept) {
            (Some(best), Some(kept)) if kept.1 < best.1 + 0.3 * reach => Some(kept.0),
            (best, _) => best.map(|best| best.0),
        };
        self.chosen
    }

    /// What a click means. One, when no other is nearly as near.
    pub fn click(&self, place: [f64; 2], targets: &[Target], reach: f64) -> Answer {
        let near = near(place, targets, reach);
        let Some(first) = near.first() else { return Answer::Nothing };
        // Things that lie on each other in the same place are one for the eyes.
        let mut different: Vec<Target> = Vec::new();
        for (target, _) in near.iter().filter(|(_, far)| *far <= first.1 + reach) {
            if !different.iter().any(|known| is_the_same(known, target)) {
                different.push(*target);
            }
        }
        if let [only] = different[..] {
            return Answer::One(only);
        }
        different.truncate(MOST);
        Answer::Several(different)
    }

    pub fn forget(&mut self) {
        self.chosen = None;
    }
}

/// Those that can be meant and how far they are, the nearest first.
fn near(place: [f64; 2], targets: &[Target], reach: f64) -> Vec<(Target, f64)> {
    let mut near: Vec<(Target, f64)> = targets.iter().map(|target| (*target, far(place, target))).collect();
    near.retain(|(_, far)| *far <= 1.6 * reach);
    near.sort_by(|a, b| a.1.total_cmp(&b.1));
    near
}

/// How far it is from the place to the thing. Inside of a large one it is a little more than inside of a small one, which lies
/// on top of it.
fn far([x, y]: [f64; 2], target: &Target) -> f64 {
    let [left, top, width, height] = target.frame;
    let beside = (left - x).max(0.0).max(x - left - width).hypot((top - y).max(0.0).max(y - top - height));
    let inside = (x - left - width / 2.0).hypot(y - top - height / 2.0);
    beside + 0.15 * inside.min(400.0)
}

/// `other` lies in `one` and is hardly smaller.
fn is_the_same(one: &Target, other: &Target) -> bool {
    let ([left, top, width, height], [x, y, wide, high]) = (one.frame, other.frame);
    let is_inside =
        x >= left - 3.0 && y >= top - 3.0 && x + wide <= left + width + 3.0 && y + high <= top + height + 3.0;
    is_inside && wide > 0.8 * width
}

#[cfg(test)]
mod tests;

//! Which cameras can be relied on.

use crate::camera::Camera;

/// One with a loose cable, or on a hub that gives it too little power, comes and goes each second: it is not offered before it has
/// stayed for a moment, or everything would flicker.
#[derive(Clone, Debug, Default)]
pub struct Present {
    /// With the time since which each of them is there.
    here: Option<Vec<(Camera, f64)>>,
    losses: Vec<(Camera, f64)>,
}

impl Present {
    /// So long must one stay that was not there in the beginning.
    pub const SETTLES: f64 = 1.5;
    /// So often within `SPAN` is no accident.
    const OFTEN: usize = 3;
    const SPAN: f64 = 10.0;

    /// `gone`: the camera that has just been lost, also when it is back already. `time`: in seconds.
    pub fn see(&mut self, all: &[Camera], gone: Option<&str>, time: f64) {
        let Some(before) = &self.here else {
            self.here = Some(all.iter().map(|one| (one.clone(), f64::NEG_INFINITY)).collect());
            return;
        };
        let is_gone = |one: &Camera| gone == Some(one.id.as_str());
        for (one, _) in before {
            if is_gone(one) || !all.iter().any(|other| other.id == one.id) {
                self.losses.push((one.clone(), time));
            }
        }
        self.losses.retain(|(_, then)| time - then < 2.0 * Self::SPAN);
        let since = |one: &Camera| match before.iter().find(|(known, _)| known.id == one.id) {
            Some((_, since)) if !is_gone(one) => *since,
            _ => time,
        };
        self.here = Some(all.iter().map(|one| (one.clone(), since(one))).collect());
    }

    pub fn steady(&self, time: f64) -> Vec<Camera> {
        let here = self.here.iter().flatten();
        here.filter(|(_, since)| time - since >= Self::SETTLES).map(|(one, _)| one.clone()).collect()
    }

    /// The name of one that comes and goes.
    pub fn loose(&self, time: f64) -> Option<String> {
        let lately: Vec<&Camera> =
            self.losses.iter().filter(|(_, then)| time - then < Self::SPAN).map(|(one, _)| one).collect();
        let is_often = |one: &Camera| lately.iter().filter(|other| other.id == one.id).count() >= Self::OFTEN;
        lately.iter().rev().find(|one| is_often(one)).map(|one| one.name.clone())
    }
}

#[cfg(test)]
mod tests;

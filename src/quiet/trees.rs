//! Browsers with Chromium and apps with Electron tell what their pages hold only once they are asked to, and from
//! then on it costs them time and memory. So only the app in question is asked, only when that is needed, and it may
//! stop again once nobody has needed it for a while.

use super::{Kind, Target, desk};
use crate::hub::lock;
use std::sync::{Arc, Mutex};
use std::thread::{self, sleep};
use std::time::{Duration, Instant};

/// How long an app goes on telling after it was last needed. To begin again takes a browser two seconds, and to go on
/// costs it next to nothing: a chat app took 1.8 % of a core before and 2.1 % while it told (M4).
const REST: Duration = Duration::from_millis(if cfg!(test) { 120 } else { 600_000 });
/// How long a page may take to be told. Chrome begins two seconds after it was asked.
const COMES: Duration = Duration::from_millis(if cfg!(test) { 200 } else { 3_500 });
const LOOK_AGAIN: Duration = Duration::from_millis(if cfg!(test) { 5 } else { 100 });

struct Awake {
    pid: u32,
    kind: Kind,
    asked: Instant,
    used: Instant,
    there: bool,
}

#[derive(Default)]
pub struct Trees {
    awake: Arc<Mutex<Vec<Awake>>>,
}

impl Trees {
    /// Have this app tell what its pages hold, without waiting for it.
    pub fn wake(&self, target: &Target) {
        if !matches!(target.kind, Kind::Chromium { .. }) {
            return;
        }
        let (pid, kind, now) = (target.app.pid, target.kind, Instant::now());
        let mut awake = lock(&self.awake);
        if let Some(known) = awake.iter_mut().find(|known| known.pid == pid) {
            known.used = now;
            return;
        }
        // What something else has switched on is not for eyeline to switch off.
        if !desk::switch_tree(pid, kind, true) {
            return;
        }
        if awake.is_empty() {
            let list = self.awake.clone();
            // It lives only as long as an app is awake.
            let _ = thread::Builder::new().name("trees".into()).spawn(move || let_go(&list));
        }
        awake.push(Awake { pid, kind, asked: now, used: now, there: false });
    }

    /// The same, and wait until its page is there, or until nobody wants it any more.
    pub fn page(&self, target: &Target, go_on: &dyn Fn() -> bool) {
        self.wake(target);
        let known = |awake: &[Awake]| awake.iter().position(|known| known.pid == target.app.pid && !known.there);
        loop {
            let asked = {
                let awake = lock(&self.awake);
                let Some(i) = known(&awake) else { return };
                awake[i].asked
            };
            if desk::has_page(target) || asked.elapsed() >= COMES {
                let mut awake = lock(&self.awake);
                if let Some(i) = known(&awake) {
                    awake[i].there = true;
                }
                return;
            }
            if !go_on() {
                return;
            }
            sleep(LOOK_AGAIN);
        }
    }

    /// Eyeline ends, so nobody will need them any more.
    pub fn end(&self) {
        for app in lock(&self.awake).drain(..) {
            desk::switch_tree(app.pid, app.kind, false);
        }
    }
}

fn let_go(awake: &Mutex<Vec<Awake>>) {
    loop {
        sleep(REST / 4);
        let mut awake = lock(awake);
        awake.retain(|app| {
            let needed = app.used.elapsed() < REST;
            if !needed {
                desk::switch_tree(app.pid, app.kind, false);
            }
            needed
        });
        if awake.is_empty() {
            return;
        }
    }
}

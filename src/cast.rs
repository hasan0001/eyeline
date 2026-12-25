//! Seeing the screen of a Wayland session. No program may look there by itself: the desktop asks its person once whether
//! this one may, and which display, and then remembers it. While somebody looks, most desktops show a sign of it.

#[cfg(target_os = "linux")]
mod pipewire;
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod pod;
#[cfg(target_os = "linux")]
mod portal;

#[cfg(target_os = "linux")]
pub use screen::*;

#[cfg(target_os = "linux")]
mod screen {
    use super::pipewire::Pictures;
    use super::portal::{self, No, Shared};
    use crate::hub::lock;
    use std::sync::{Arc, Condvar, Mutex};
    use std::time::{Duration, Instant};

    /// The most pictures in a second that the desktop is asked for. What is wanted is taken out of them.
    const FPS: u32 = 30;
    /// How long somebody who wants a picture waits for the desktop, which is long enough if it does not have to ask.
    const PATIENCE: Duration = Duration::from_millis(2500);
    /// How long the first picture may take after that.
    const FIRST: Duration = Duration::from_secs(5);
    /// How long the screen stays shared after somebody has looked, for the next one who does.
    const RESTS: Duration = Duration::from_secs(10);
    const ASKS: &str = "the desktop is asking whether Eyeline may see the screen; the user has to choose the screen and \
                        allow it there, once";
    const REFUSED: &str =
        "the user has not let Eyeline see the screen; to be asked again, quit Eyeline and open it again";

    /// A screen that the desktop shares with this program.
    pub struct Cast {
        pub pictures: Pictures,
        pub size: (u32, u32),
        /// While this is there, the desktop goes on sharing.
        _shared: Shared,
    }

    #[derive(Default)]
    enum State {
        #[default]
        Closed,
        Asking,
        Open(Arc<Cast>),
        /// Why it did not work, and when that was found out.
        Failed(String, Instant),
        Refused,
    }

    static STATE: Mutex<State> = Mutex::new(State::Closed);
    static CHANGED: Condvar = Condvar::new();
    /// How large the screen was the last time.
    static SIZE: Mutex<Option<(u32, u32)>> = Mutex::new(None);

    pub fn last_size() -> Option<(u32, u32)> {
        *lock(&SIZE)
    }

    fn open() -> Result<Arc<Cast>, No> {
        let (shared, fd, node) = portal::ask()?;
        let pictures = Pictures::open(fd, node, FPS).map_err(No::Failed)?;
        let size = pictures.size(FIRST).map_err(No::Failed)?;
        *lock(&SIZE) = Some(size);
        Ok(Arc::new(Cast { pictures, size, _shared: shared }))
    }

    /// The shared screen. If the desktop has to ask its person first, this says so instead of waiting for them.
    pub fn screen() -> Result<Arc<Cast>, String> {
        let mut state = lock(&STATE);
        match &*state {
            State::Open(cast) => return Ok(cast.clone()),
            State::Refused => return Err(REFUSED.into()),
            State::Failed(why, at) if at.elapsed() < Duration::from_secs(1) => return Err(why.clone()),
            State::Asking => {}
            State::Closed | State::Failed(..) => {
                let ask = || {
                    let now = match open() {
                        Ok(cast) => State::Open(cast),
                        Err(No::Refused) => State::Refused,
                        Err(No::Failed(why)) => State::Failed(why, Instant::now()),
                    };
                    *lock(&STATE) = now;
                    CHANGED.notify_all();
                };
                let begun = std::thread::Builder::new().name("portal".into()).spawn(ask);
                begun.map_err(|e| e.to_string())?;
                *state = State::Asking;
            }
        }
        let asking = |state: &mut State| matches!(state, State::Asking);
        let waited = CHANGED.wait_timeout_while(state, PATIENCE, asking).unwrap_or_else(|e| e.into_inner());
        match &*waited.0 {
            State::Open(cast) => Ok(cast.clone()),
            State::Refused => Err(REFUSED.into()),
            State::Failed(why, _) => Err(why.clone()),
            State::Asking | State::Closed => Err(ASKS.into()),
        }
    }

    /// Nobody looks at it any more. It is closed after a while, unless somebody else has begun to look.
    pub fn let_go(cast: Arc<Cast>) {
        let rest = move || {
            std::thread::sleep(RESTS);
            let mut state = lock(&STATE);
            // This one here, and the one that is kept for the next who looks.
            let is_last = Arc::strong_count(&cast) == 2;
            if matches!(&*state, State::Open(open) if Arc::ptr_eq(open, &cast)) && is_last {
                *state = State::Closed;
            }
            drop(state);
            drop(cast);
        };
        let _ = std::thread::Builder::new().name("portal".into()).spawn(rest);
    }

    /// The desktop has ended it, or it broke.
    pub fn forget(cast: &Arc<Cast>) {
        let mut state = lock(&STATE);
        if matches!(&*state, State::Open(open) if Arc::ptr_eq(open, cast)) {
            *state = State::Closed;
        }
    }
}

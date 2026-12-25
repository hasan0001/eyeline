//! A camera that runs: one thread takes its pictures, another one hands on the newest. Neither ever waits for the other, so the
//! camera can be let go at any time.

use super::pixels::Shape;
use super::{Open, Trouble};
use crate::Picture;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

/// Some webcams need several seconds until they run.
const OPENING: Duration = Duration::from_secs(8);
/// A camera whose program or driver hangs is left behind after this. Its thread ends when it answers again.
const CLOSING: Duration = Duration::from_millis(800);

pub type Each = Box<dyn FnMut(Picture) + Send>;

/// Where the newest picture lies, as the camera wrote it, until somebody has time to read it.
#[derive(Default)]
pub struct Tray {
    held: Mutex<Held>,
    came: Condvar,
    closed: Condvar,
}

#[derive(Default)]
struct Held {
    newest: Option<(Shape, Vec<u8>)>,
    /// The memory of a picture that has been read, for the next one.
    spare: Vec<u8>,
    is_closed: bool,
}

impl Tray {
    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// An older one that nobody has read is lost.
    pub fn put(&self, shape: Shape, data: &[u8]) {
        let mut own = std::mem::take(&mut self.held().spare);
        own.clear();
        own.extend_from_slice(data);
        let mut held = self.held();
        if let Some((_, old)) = held.newest.replace((shape, own)) {
            held.spare = old;
        }
        self.came.notify_one();
    }

    /// Waits for a picture. None: nobody wants one any more.
    fn take(&self) -> Option<(Shape, Vec<u8>)> {
        let wait = |held: &mut Held| held.newest.is_none() && !held.is_closed;
        let mut held = self.came.wait_while(self.held(), wait).unwrap_or_else(PoisonError::into_inner);
        if held.is_closed { None } else { held.newest.take() }
    }

    fn close(&self) {
        self.held().is_closed = true;
        self.came.notify_all();
        self.closed.notify_all();
    }

    pub fn is_closed(&self) -> bool {
        self.held().is_closed
    }

    /// Waits until nobody wants pictures any more, or for so long. Says whether that is so.
    pub fn wait(&self, longest: Duration) -> bool {
        let open = |held: &mut Held| !held.is_closed;
        let waited = self.closed.wait_timeout_while(self.held(), longest, open);
        waited.unwrap_or_else(PoisonError::into_inner).0.is_closed
    }
}

/// `drive` opens a camera in a thread of its own, calls what it is given as soon as the camera runs, and puts pictures into the
/// tray until that is closed or the camera has gone. Then it lets the camera go.
pub fn run(
    drive: impl FnOnce(&Arc<Tray>, &dyn Fn()) -> Result<(), Trouble> + Send + 'static,
    each: Each,
) -> Result<Box<dyn Open>, Trouble> {
    let tray = Arc::new(Tray::default());
    let (tell, told) = channel();
    let running = Running { tray: tray.clone(), told };
    let start = |name: &str, work: Box<dyn FnOnce() + Send>| thread::Builder::new().name(name.into()).spawn(work);

    let theirs = tray.clone();
    let work = move || {
        // Dropping `tell` says that it has ended.
        let ran = drive(&theirs, &|| _ = tell.send(Ok(())));
        if let Err(trouble) = ran {
            let _ = tell.send(Err(trouble));
        }
    };
    start("eyeline-camera", Box::new(work)).map_err(|_| Trouble::Missing)?;
    running.told.recv_timeout(OPENING).unwrap_or(Err(Trouble::Missing))?;
    start("eyeline-pictures", Box::new(move || hand_on(&tray, each))).map_err(|_| Trouble::Missing)?;
    Ok(Box::new(running))
}

fn hand_on(tray: &Tray, mut each: Each) {
    /// Also when `each` fails: a camera that nobody looks at must not stay on.
    struct Closes<'a>(&'a Tray);
    impl Drop for Closes<'_> {
        fn drop(&mut self) {
            self.0.close();
        }
    }
    let _closes = Closes(tray);
    while let Some((shape, data)) = tray.take() {
        let picture = shape.read(&data);
        tray.held().spare = data;
        if let Some(picture) = picture.filter(|_| !tray.is_closed()) {
            each(picture);
        }
    }
}

struct Running {
    tray: Arc<Tray>,
    told: Receiver<Result<(), Trouble>>,
}

impl Open for Running {}

impl Drop for Running {
    /// It waits for the camera, so that it can be opened again at once, but never for `each`, which may be what drops it.
    fn drop(&mut self) {
        self.tray.close();
        while !matches!(
            self.told.recv_timeout(CLOSING),
            Err(RecvTimeoutError::Disconnected | RecvTimeoutError::Timeout)
        ) {}
    }
}

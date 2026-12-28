//! The capture thread. It sleeps until a consumer wants frames, runs the
//! recorder only while someone does, and publishes a frame only when a tile of
//! it changed.

use crate::encode::{Encoder, fit, resize_rgba};
use crate::hub::{Frame, Hub, Meta, ScreenGeom, TILE_COLS, TILE_ROWS, TILES, WATCHES};
use crate::quiet::{Point, desk};
use crate::rank::{Rank, this_thread};
use crate::settings::Store;
#[cfg(unix)]
use crate::shm::Shm;
use fast_image_resize::Resizer;
#[cfg(target_os = "linux")]
use shots::{Frame as Shot, FrameBufferPool};
use std::ops::ControlFlow::{self, Break, Continue};
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::thread;
use std::time::{Duration, Instant};
#[cfg(not(target_os = "linux"))]
use xcap::{Frame as Shot, FrameBufferPool, Monitor};

#[cfg_attr(target_os = "macos", path = "capture/macos.rs")]
#[cfg_attr(windows, path = "capture/windows.rs")]
#[cfg_attr(target_os = "linux", path = "capture/linux.rs")]
mod recorder;
#[cfg(any(target_os = "linux", test))]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub mod shots;

use recorder::Recorder;

/// How long a blocked recv waits before the loop re-checks demand, and how long after a pause and while it holds a picture
/// back that somebody may want at once.
const POLL: Duration = Duration::from_millis(50);
const PAUSE: Duration = Duration::from_millis(250);
const HOLDS: Duration = Duration::from_millis(10);
/// How often to look whether the display changed its size or place, which moves every click.
const DISPLAY_CHECK: Duration = Duration::from_secs(1);
/// Frames land a little before their nominal time; this keeps them from being dropped as early.
const EARLY: f32 = 0.9;

pub struct Settings {
    pub monitor: usize,
    /// Longest side of a working frame.
    pub max_edge: u32,
    /// Whether the owner paused.
    pub owner: Arc<Store>,
    #[cfg(unix)]
    pub shm: Option<Shm>,
}

/// Which display the pictures show, and how large they are at most.
pub struct Camera {
    pub monitor: usize,
    pub max_edge: u32,
}

impl Camera {
    /// What the newest picture shows and its size, or what the next one will.
    pub fn screen(&self, newest: Option<Meta>) -> Result<(ScreenGeom, (u32, u32)), String> {
        if let Some(meta) = newest {
            return Ok((meta.screen, (meta.width, meta.height)));
        }
        let (_, screen) = display(self.monitor)?;
        Ok((screen, fit(screen.width, screen.height, self.max_edge, self.max_edge)))
    }
}

/// One picture of a window alone, also when others cover it. It has no number, because nothing is compared with it.
pub fn window(number: i64, place: ScreenGeom, size: (u32, u32)) -> Result<Frame, String> {
    let (width, height, rgba) = recorder::window(number, size)?;
    Ok(Frame { seq: 0, width, height, rgba, tiles: Arc::from([]), screen: place })
}

enum Exit {
    Idle,
    /// The recorder no longer fits: its rate, its display, or what it leaves out.
    Restart,
    /// The owner paused.
    Paused,
}

/// The newest picture, as it came, until everybody who wants it has had it.
struct Newest {
    shot: Shot,
    came: Instant,
    /// Where the pointer was then.
    pointer: Option<Point>,
    /// It was looked at for what changes, and a small one was made of it.
    is_seen: bool,
    is_out: bool,
}

struct Capture {
    hub: Arc<Hub>,
    encoder: Arc<Encoder>,
    cfg: Settings,
    seq: u64,
    /// Buffer recovered from the previous frame, reused for the next one.
    spare: Vec<u8>,
    resizer: Resizer,
    /// Size and tiles of the last published frame.
    prev: Option<(u32, u32, [u64; TILES])>,
}

pub fn spawn(hub: Arc<Hub>, encoder: Arc<Encoder>, cfg: Settings) {
    hub.set_owner(cfg.owner.clone());
    let mut cap = Capture { hub, encoder, cfg, seq: 0, spare: Vec::new(), resizer: Resizer::new(), prev: None };
    let run = move || {
        this_thread(Rank::Looks);
        cap.run()
    };
    thread::Builder::new().name("capture".into()).spawn(run).expect("spawn capture thread");
}

#[cfg(target_os = "linux")]
pub use recorder::display;

/// Monitor `n` and where it is now.
#[cfg(not(target_os = "linux"))]
pub fn display(n: usize) -> Result<(Monitor, ScreenGeom), String> {
    let read = || -> xcap::XCapResult<_> {
        let Some(m) = Monitor::all()?.into_iter().nth(n) else { return Ok(None) };
        let screen = ScreenGeom { x: m.x()?, y: m.y()?, width: m.width()?, height: m.height()? };
        Ok(Some((m, screen)))
    };
    read().map_err(|e| e.to_string())?.ok_or_else(|| format!("no monitor {n}"))
}

impl Capture {
    fn run(&mut self) {
        loop {
            self.hub.wait_for_demand();
            let exit = self.session();
            if matches!(exit, Ok(Exit::Restart)) {
                continue;
            }
            self.hub.set_running(false);
            self.forget();
            match exit {
                Ok(Exit::Paused) => thread::sleep(PAUSE),
                Ok(_) => {}
                Err(e) => {
                    eprintln!("eyeline: capture stopped: {e}");
                    self.hub.set_capture_error(Some(e));
                    thread::sleep(Duration::from_secs(2));
                }
            }
        }
    }

    /// Drop every trace of the frames taken so far, wherever a client could read one.
    fn forget(&mut self) {
        self.hub.clear();
        self.hub.changes.forget();
        self.encoder.release();
        #[cfg(unix)]
        if let Some(shm) = self.cfg.shm.as_mut() {
            shm.clear();
        }
        self.prev = None;
        self.spare = Vec::new();
        self.resizer = Resizer::new();
    }

    fn session(&mut self) -> Result<Exit, String> {
        let settings = self.cfg.owner.version();
        if self.cfg.owner.get().paused {
            return Ok(Exit::Paused);
        }
        let n = self.cfg.monitor;
        #[cfg(target_os = "linux")]
        recorder::prepare()?;
        let (monitor, screen) = display(n)?;
        let Some(wanted) = self.hub.effective_fps() else { return Ok(Exit::Idle) };
        let rec_fps = wanted.ceil().max(1.0) as u32;
        let pool = FrameBufferPool::new(2);
        let rec = Recorder::start(&monitor, (screen.width, screen.height), rec_fps, &pool)?;
        self.hub.set_capture_error(None);
        self.hub.set_running(true);
        let moved = || display(n).is_ok_and(|(_, now)| now != screen);
        self.pump(|wait| rec.next(wait), moved, &pool, rec_fps, screen, settings)
    }

    /// Publish what `next` delivers until demand ends, the rate no longer fits, the display `moved`, or
    /// the owner's settings are no longer version `settings`.
    fn pump(
        &mut self,
        mut next: impl FnMut(Duration) -> ControlFlow<Result<Exit, String>, Option<Shot>>,
        moved: impl Fn() -> bool,
        pool: &FrameBufferPool,
        rec_fps: u32,
        screen: ScreenGeom,
        settings: u64,
    ) -> Result<Exit, String> {
        // None until the first frame goes out; `Instant::now() - 1h` panics soon after boot on Windows.
        let (mut last, mut looked): (Option<Instant>, Option<Instant>) = (None, None);
        let began = Instant::now();
        let mut checked = began;
        let mut newest: Option<Newest> = None;
        self.hub.settle();
        loop {
            let Some(eff) = self.hub.effective_fps() else { return Ok(Exit::Idle) };
            let need = eff.ceil().max(1.0) as u32;
            // Whoever begins to watch has to know how the screen looked before. It shows the picture that is held back, or
            // else a new recorder has to begin, because this one gives none as long as the screen is still.
            let is_blank = self.hub.changes.is_blank_since(began);
            newest.iter_mut().for_each(|now| now.is_seen &= !is_blank);
            // From one recorder to the next nothing is seen, so whoever watches keeps the one that is quick enough for them.
            let fits = need <= rec_fps && need * 2 >= rec_fps;
            let is_kept = rec_fps >= WATCHES as u32 && self.hub.watch_fps().is_some();
            if !(fits || is_kept) || is_blank && newest.is_none() {
                return Ok(Exit::Restart);
            }
            if checked.elapsed() >= DISPLAY_CHECK {
                if moved() {
                    // The same picture has to go out again with its new place.
                    self.prev = None;
                    return Ok(Exit::Restart);
                }
                checked = Instant::now();
            }
            let raw = next(if newest.is_some() { HOLDS } else { POLL });
            // Checked after the wait, so a frame that arrives with a pause is never published. Cleared
            // here because stopping the recorder can take seconds.
            if self.cfg.owner.version() != settings {
                self.forget();
                return Ok(Exit::Paused);
            }
            let watch_fps = self.hub.watch_fps();
            match raw {
                Continue(Some(shot)) => {
                    self.hub.captured.fetch_add(1, Relaxed);
                    let pointer = watch_fps.and_then(|_| desk::pointer());
                    let new = Newest { shot, came: Instant::now(), pointer, is_seen: false, is_out: false };
                    if let Some(old) = newest.replace(new) {
                        self.hub.dropped_interval.fetch_add(u64::from(!old.is_out), Relaxed);
                        pool.recycle(old.shot.raw);
                    }
                }
                Continue(None) => {}
                Break(end) => return end,
            }
            let Some(now) = &mut newest else { continue };
            // As it comes, because making it small costs ten times as much as looking at it.
            if !now.is_seen && watch_fps.is_some_and(|fps| !too_soon(looked, fps)) {
                looked = Some(Instant::now());
                let (size, pointer) = ((now.shot.width, now.shot.height), now.pointer.or_else(desk::pointer));
                self.hub.changes.look(&now.shot.raw, size, screen, pointer, now.came);
                now.is_seen = true;
            }
            // One that comes too soon is kept until its time has come: if the screen is still from then on, no other one comes.
            let is_due = |hub: &Hub| hub.picture_fps().is_some_and(|fps| !too_soon(last, fps));
            if !now.is_out && (is_due(&self.hub) || self.hub.owes()) {
                last = Some(Instant::now());
                self.publish(&now.shot, screen)?;
                now.is_out = true;
            }
            if now.is_out && (now.is_seen || watch_fps.is_none()) {
                newest.take().into_iter().for_each(|old| pool.recycle(old.shot.raw));
            }
        }
    }

    /// Make it small, and give it out if it looks different from the last one.
    fn publish(&mut self, raw: &Shot, screen: ScreenGeom) -> Result<(), String> {
        let (w, h) = fit(raw.width, raw.height, self.cfg.max_edge, self.cfg.max_edge);
        let mut rgba = std::mem::take(&mut self.spare);
        if (w, h) == (raw.width, raw.height) {
            rgba.clear();
            rgba.extend_from_slice(&raw.raw);
        } else {
            resize_rgba(&mut self.resizer, (raw.width, raw.height, &raw.raw), (w, h), &mut rgba)?;
        }

        let mut tiles = [0u64; TILES];
        hash_tiles(&rgba, w as usize, h as usize, &mut tiles);
        if self.prev.as_ref().is_some_and(|(pw, ph, pt)| (*pw, *ph) == (w, h) && *pt == tiles) {
            self.hub.unchanged.fetch_add(1, Relaxed);
            self.spare = rgba;
            self.hub.settle();
            return Ok(());
        }
        self.prev = Some((w, h, tiles));

        self.seq += 1;
        let frame = Frame { seq: self.seq, width: w, height: h, rgba, tiles: Arc::from(&tiles[..]), screen };
        #[cfg(unix)]
        if let Some(shm) = self.cfg.shm.as_mut() {
            shm.write(&frame);
        }
        if let Some(old) = self.hub.publish(frame).and_then(|f| Arc::try_unwrap(f).ok()) {
            self.spare = old.rgba;
        }
        Ok(())
    }
}

/// Whether a frame arriving now is too close to the last one sent (`None`: nothing sent yet) for `fps`.
fn too_soon(last: Option<Instant>, fps: f32) -> bool {
    last.is_some_and(|t| t.elapsed().as_secs_f32() < EARLY / fps)
}

/// What tells whether a picture is still the same, and where not: eight bytes for each tile of the grid.
pub fn marks(frame: &Frame) -> Vec<u8> {
    let mut tiles = [0; TILES];
    hash_tiles(&frame.rgba, frame.width as usize, frame.height as usize, &mut tiles);
    tiles.iter().flat_map(|tile| tile.to_le_bytes()).collect()
}

/// One hash per tile of the fixed grid. Rows of a tile are chained through the seed.
fn hash_tiles(rgba: &[u8], w: usize, h: usize, out: &mut [u64; TILES]) {
    for ty in 0..TILE_ROWS {
        let (y0, y1) = (ty * h / TILE_ROWS, (ty + 1) * h / TILE_ROWS);
        for tx in 0..TILE_COLS {
            let (x0, x1) = (tx * w / TILE_COLS, (tx + 1) * w / TILE_COLS);
            let mut hash = 0u64;
            for y in y0..y1 {
                hash = xxhash_rust::xxh3::xxh3_64_with_seed(&rgba[(y * w + x0) * 4..(y * w + x1) * 4], hash);
            }
            out[ty * TILE_COLS + tx] = hash;
        }
    }
}

/// A made-up screen before the real loop. It gives pictures as macOS does: one when it begins, and then one when something
/// has changed, but no sooner after the last than the rate says.
#[cfg(test)]
pub mod rig {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};

    pub struct Rig {
        /// The times that it is asked for count from here.
        pub began: Instant,
        /// How often a recorder has begun.
        pub recorders: Arc<AtomicU32>,
        is_over: Arc<AtomicBool>,
        thread: Option<thread::JoinHandle<()>>,
    }

    impl Drop for Rig {
        fn drop(&mut self) {
            self.is_over.store(true, SeqCst);
            self.thread.take().map(|thread| thread.join());
        }
    }

    /// `shows` says what is on the screen after so many milliseconds, and `paint` makes a picture of it.
    pub fn show<T: PartialEq>(
        (hub, owner): (&Arc<Hub>, &Arc<Store>),
        (size, screen): ((u32, u32), ScreenGeom),
        shows: impl Fn(u32) -> T + Send + 'static,
        paint: impl Fn(&T, &mut Vec<u8>) + Send + 'static,
    ) -> Rig {
        let cfg = Settings {
            monitor: 0,
            max_edge: 1280,
            owner: owner.clone(),
            #[cfg(unix)]
            shm: None,
        };
        let (hub, encoder) = (hub.clone(), Arc::new(Encoder::new()));
        let mut cap = Capture { hub, encoder, cfg, seq: 0, spare: Vec::new(), resizer: Resizer::new(), prev: None };
        let (began, is_over) = (Instant::now(), Arc::new(AtomicBool::new(false)));
        let (over, recorders) = (is_over.clone(), Arc::new(AtomicU32::new(0)));
        let begun = recorders.clone();
        let run = move || {
            while !over.load(SeqCst) {
                let fps = cap.hub.effective_fps().map(|fps| fps.ceil().max(1.0) as u32);
                let Some(fps) = fps.filter(|_| !cap.cfg.owner.get().paused) else {
                    thread::sleep(Duration::from_millis(1));
                    continue;
                };
                begun.fetch_add(1, SeqCst);
                let (mut last, mut out) = (None::<T>, None::<Instant>);
                let pool = FrameBufferPool::new(2);
                let next = |wait: Duration| {
                    let until = Instant::now() + wait;
                    loop {
                        if over.load(SeqCst) {
                            return Break(Ok(Exit::Idle));
                        }
                        let is_time = out.is_none_or(|out| out.elapsed() >= Duration::from_secs(1) / fps);
                        let now = shows(began.elapsed().as_millis() as u32);
                        if is_time && last.as_ref() != Some(&now) {
                            let mut raw = pool.take(size.0 as usize * size.1 as usize * 4);
                            paint(&now, &mut raw);
                            (last, out) = (Some(now), Some(Instant::now()));
                            return Continue(Some(Shot::new(size.0, size.1, raw)));
                        }
                        if Instant::now() >= until {
                            return Continue(None);
                        }
                        thread::sleep(Duration::from_millis(1));
                    }
                };
                let settings = cap.cfg.owner.version();
                let exit = cap.pump(next, || false, &pool, fps, screen, settings);
                if !matches!(exit, Ok(Exit::Restart)) {
                    cap.forget();
                }
            }
        };
        Rig { began, recorders, is_over, thread: Some(thread::spawn(run)) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_fit_inside_a_square_so_portrait_screens_are_capped_too() {
        assert_eq!(fit(2560, 1440, 1280, 1280), (1280, 720));
        assert_eq!(fit(1080, 1920, 1280, 1280), (720, 1280));
        assert_eq!(fit(800, 600, 1280, 1280), (800, 600));
    }

    #[test]
    fn the_first_frame_is_never_too_soon_and_the_next_one_may_be() {
        assert!(!too_soon(None, 1.0));
        assert!(too_soon(Some(Instant::now()), 1.0));
        // Not `now - 1.2 s`: that is the same panic on a freshly booted Windows host.
        if let Some(earlier) = Instant::now().checked_sub(Duration::from_millis(1200)) {
            assert!(!too_soon(Some(earlier), 1.0));
        }
    }

    #[test]
    fn only_the_tile_that_changed_gets_a_new_hash() {
        let (w, h) = (640usize, 360usize);
        let mut img = vec![7u8; w * h * 4];
        let mut before = [0u64; TILES];
        hash_tiles(&img, w, h, &mut before);
        // Pixel (5, 5) lies in tile (0, 0).
        img[(5 * w + 5) * 4] = 200;
        let mut after = [0u64; TILES];
        hash_tiles(&img, w, h, &mut after);
        let changed: Vec<usize> = (0..TILES).filter(|&i| before[i] != after[i]).collect();
        assert_eq!(changed, vec![0]);
    }

    fn capture(owner: &Arc<Store>, monitor: usize) -> Capture {
        let hub = Hub::new();
        hub.set_owner(owner.clone());
        let cfg = Settings {
            monitor,
            max_edge: 64,
            owner: owner.clone(),
            #[cfg(unix)]
            shm: None,
        };
        let encoder = Arc::new(Encoder::new());
        Capture { hub, encoder, cfg, seq: 0, spare: Vec::new(), resizer: Resizer::new(), prev: None }
    }

    #[test]
    fn a_pause_stops_capture_and_nothing_taken_before_it_comes_back() {
        use crate::encode::View;
        let path = crate::settings::tests::temp("capture-pause");
        let owner = Store::open(path.clone()).unwrap();
        let mut cap = capture(&owner, 0);
        #[cfg(unix)]
        let segment = format!("eyeline-p{}", std::process::id());
        #[cfg(unix)]
        {
            cap.cfg.shm = Some(Shm::create(&segment, 64).unwrap());
        }
        let (hub, encoder) = (cap.hub.clone(), cap.encoder.clone());
        let (_demand, _watch) = (hub.join(100.0), hub.watch());
        let view = View { max_w: 64, max_h: 64, quality: 70, max_bytes: None };

        let screen = |shade: u8| Continue(Some(Shot::new(64, 36, vec![shade; 64 * 36 * 4])));
        let mut before = None;
        let mut asked = 0;
        let source = |_: Duration| {
            asked += 1;
            match asked {
                1 => screen(10),
                2 => {
                    let frame = hub.latest().expect("the first frame is out");
                    assert!(hub.changes.screen().is_some(), "it was looked at too");
                    encoder.encode(&frame, &view).unwrap();
                    before = Some(frame);
                    #[cfg(unix)]
                    assert_eq!(crate::shm::tests::read(&segment).1, 64);
                    // The owner pauses while this frame is on its way.
                    owner.update(|s| s.paused = true).unwrap();
                    screen(200)
                }
                _ => panic!("a paused engine asked for another frame"),
            }
        };
        let exit = cap.pump(source, || false, &FrameBufferPool::new(2), 100, ScreenGeom::default(), owner.version());
        assert!(matches!(exit, Ok(Exit::Paused)));
        assert_eq!(hub.changes.screen(), None, "what was seen before the pause is still known");
        #[cfg(unix)]
        assert_eq!(crate::shm::tests::read(&segment).1, 0, "shared memory still held a frame");

        owner.update(|s| s.paused = false).unwrap();
        assert!(hub.latest().is_none(), "a frame from before the pause came back");
        assert_eq!(hub.published.load(Relaxed), 1);
        encoder.encode(&before.unwrap(), &view).unwrap();
        assert_eq!(encoder.cache_hits.load(Relaxed), 0, "a JPEG from before the pause was still cached");
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_picture_that_came_too_soon_goes_out_when_its_time_has_come() {
        let owner = Store::open(std::env::temp_dir().join("eyeline-no-such-settings.json")).unwrap();
        let mut cap = capture(&owner, 0);
        let hub = cap.hub.clone();
        let _demand = hub.join(6.0);
        let (mut asked, began) = (0, Instant::now());
        // The screen changes once more right after the first picture, and is still from then on.
        let source = |wait: Duration| {
            asked += 1;
            match asked {
                1 | 2 => Continue(Some(Shot::new(64, 36, vec![asked * 20; 64 * 36 * 4]))),
                _ if began.elapsed() > Duration::from_millis(600) => Break(Ok(Exit::Idle)),
                _ => {
                    thread::sleep(wait.min(Duration::from_millis(50)));
                    Continue(None)
                }
            }
        };
        let _ = cap.pump(source, || false, &FrameBufferPool::new(2), 10, ScreenGeom::default(), owner.version());
        assert_eq!(hub.latest().map(|frame| (frame.seq, frame.rgba[0])), Some((2, 40)), "the last change is lost");
    }

    /// Screens of one colour each, one after the other.
    fn shades(hub: &Arc<Hub>, owner: &Arc<Store>, shows: impl Fn(u32) -> u8 + Send + 'static) -> rig::Rig {
        rig::show((hub, owner), ((64, 36), ScreenGeom::default()), shows, |shade, raw| {
            raw.clear();
            raw.resize(64 * 36 * 4, *shade);
        })
    }

    fn eventually(what: impl Fn() -> bool) {
        let began = Instant::now();
        while !what() {
            assert!(began.elapsed() < Duration::from_secs(5), "it never came");
            thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn who_only_watches_costs_no_small_pictures_and_who_asks_for_one_gets_the_newest() {
        let owner = Store::open(std::env::temp_dir().join("eyeline-no-such-settings.json")).unwrap();
        let hub = Hub::new();
        let _rig = shades(&hub, &owner, |ms| if ms < 5000 { (ms / 40) as u8 } else { 200 });
        let _watch = hub.watch();
        eventually(|| hub.captured.load(Relaxed) > 8);
        assert_eq!((hub.published.load(Relaxed), hub.picture_fps()), (0, None));
        // Somebody wants one a second. The first comes at once, and the second only when it is asked for.
        let _pictures = hub.join(1.0);
        eventually(|| hub.latest().is_some());
        thread::sleep(Duration::from_millis(200));
        assert_eq!(hub.published.load(Relaxed), 1);
        let old = hub.latest().unwrap().rgba[0];
        hub.catch_up();
        let new = hub.latest().unwrap().rgba[0];
        assert!(new >= old + 4, "{old} and {new}");
        assert_eq!(hub.published.load(Relaxed), 2);
    }

    #[test]
    fn whoever_begins_to_watch_a_still_screen_learns_how_it_looks_also_when_it_was_recorded_already() {
        let owner = Store::open(std::env::temp_dir().join("eyeline-no-such-settings.json")).unwrap();
        let hub = Hub::new();
        let _rig = shades(&hub, &owner, |_| 50);
        let _pictures = hub.join(30.0);
        eventually(|| hub.latest().is_some());
        let _watch = hub.watch();
        assert!(hub.changes.has_looked(Duration::from_secs(5)));
    }

    #[test]
    fn the_limit_of_the_processor_leaves_enough_looks_and_holds_for_pictures() {
        let owner = Store::open(std::env::temp_dir().join("eyeline-no-such-settings.json")).unwrap();
        let hub = Hub::new();
        hub.set_limit(0.5);
        assert_eq!(hub.effective_fps(), None);
        let _pictures = hub.join(4.0);
        assert_eq!(hub.effective_fps(), Some(0.5));
        let watch = hub.watch();
        assert_eq!((hub.effective_fps(), hub.watch_fps(), hub.picture_fps()), (Some(30.0), Some(20.0), Some(0.5)));
        let _rig = shades(&hub, &owner, |ms| (ms / 20) as u8);
        assert!(hub.changes.has_looked(Duration::from_secs(5)));
        drop(watch);
        assert_eq!((hub.effective_fps(), hub.changes.screen()), (Some(0.5), None));
    }

    #[test]
    fn no_new_recorder_begins_while_somebody_watches_however_the_limit_and_the_wishes_change() {
        let owner = Store::open(std::env::temp_dir().join("eyeline-no-such-settings.json")).unwrap();
        let hub = Hub::new();
        hub.set_limit(2.8);
        let rig = shades(&hub, &owner, |ms| (ms / 20) as u8);
        let _watch = hub.watch();
        eventually(|| hub.changes.has_looked(Duration::ZERO));
        for limit in [3.5, 12.0, 20.5, 24.0, 28.5, 36.0, 60.0, 2.0] {
            hub.set_limit(limit);
            let _pictures = hub.join(60.0);
            thread::sleep(Duration::from_millis(80));
        }
        assert_eq!(rig.recorders.load(Relaxed), 1, "between two of them nothing is seen");
    }

    #[test]
    fn a_display_that_changed_is_read_again() {
        let path = crate::settings::tests::temp("capture-moved");
        let owner = Store::open(path.clone()).unwrap();
        let mut cap = capture(&owner, 0);
        let hub = cap.hub.clone();
        let _demand = hub.join(100.0);
        let source = |_: Duration| {
            thread::sleep(Duration::from_millis(50));
            Continue(Some(Shot::new(64, 36, vec![10; 64 * 36 * 4])))
        };
        let moved = || hub.published.load(Relaxed) == 1;
        let exit = cap.pump(source, moved, &FrameBufferPool::new(2), 100, ScreenGeom::default(), owner.version());
        assert!(matches!(exit, Ok(Exit::Restart)));
        assert!(cap.prev.is_none(), "the same picture would not go out again with its new place");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn a_paused_engine_never_opens_the_screen() {
        let path = crate::settings::tests::temp("capture-paused");
        let owner = Store::open(path.clone()).unwrap();
        // No such monitor, so even a broken pause cannot capture anything here.
        let mut cap = capture(&owner, usize::MAX);
        let _demand = cap.hub.join(1.0);
        assert!(cap.session().is_err(), "unpaused, it looks for the monitor");
        owner.update(|s| s.paused = true).unwrap();
        assert!(matches!(cap.session(), Ok(Exit::Paused)));
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    /// Worst case: every frame changed. Times the whole per-frame path on a real screenshot.
    /// Run: cargo test --release pipeline_cost -- --ignored --nocapture
    #[test]
    #[ignore = "captures the real screen"]
    #[cfg(not(target_os = "linux"))]
    fn pipeline_cost_per_changed_frame() {
        use crate::encode::View;
        let shot = Monitor::all().unwrap().remove(0).capture_image().unwrap();
        let (sw, sh, src) = (shot.width(), shot.height(), shot.as_raw().clone());
        let (w, h) = fit(sw, sh, 1280, 1280);
        let (mut resizer, mut rgba, mut tiles, enc) = (Resizer::new(), Vec::new(), [0u64; TILES], Encoder::new());
        let view = View { max_w: 1280, max_h: 800, quality: 70, max_bytes: None };
        let runs = 50;
        let (mut capture_ms, mut encode_ms) = (Vec::new(), Vec::new());
        for seq in 1..=runs {
            let t = Instant::now();
            resize_rgba(&mut resizer, (sw, sh, &src), (w, h), &mut rgba).unwrap();
            hash_tiles(&rgba, w as usize, h as usize, &mut tiles);
            capture_ms.push(t.elapsed().as_secs_f64() * 1e3);
            let frame = Frame {
                seq,
                width: w,
                height: h,
                rgba: std::mem::take(&mut rgba),
                tiles: Arc::from(&tiles[..]),
                screen: ScreenGeom::default(),
            };
            let t = Instant::now();
            let out = enc.encode(&frame, &view).unwrap();
            encode_ms.push(t.elapsed().as_secs_f64() * 1e3);
            assert_eq!(&out.jpeg[..2], &[0xFF, 0xD8]);
            rgba = frame.rgba;
        }
        assert_eq!(enc.encodes.load(Relaxed), runs);
        let median = |v: &mut Vec<f64>| {
            v.sort_by(f64::total_cmp);
            v[v.len() / 2]
        };
        let (c, e) = (median(&mut capture_ms), median(&mut encode_ms));
        println!(
            "{sw}x{sh} -> {w}x{h}, {runs} runs: downscale+hash {c:.2} ms, encode {e:.2} ms, total {:.2} ms per changed frame",
            c + e
        );
    }
}

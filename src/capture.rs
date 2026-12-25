//! The capture thread. It sleeps until a consumer wants frames, runs the
//! recorder only while someone does, and publishes a frame only when a tile of
//! it changed.

use crate::encode::{Encoder, fit, resize_rgba};
use crate::hub::{Frame, Hub, Meta, ScreenGeom, TILE_COLS, TILE_ROWS, TILES};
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

/// How long a blocked recv waits before the loop re-checks demand.
const POLL: Duration = Duration::from_millis(250);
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
                Ok(Exit::Paused) => thread::sleep(POLL),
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
        let mut last: Option<Instant> = None;
        let mut checked = Instant::now();
        loop {
            let Some(eff) = self.hub.effective_fps() else { return Ok(Exit::Idle) };
            let need = eff.ceil().max(1.0) as u32;
            if need > rec_fps || need * 2 < rec_fps {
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
            let raw = next(POLL);
            // Checked after the wait, so a frame that arrives with a pause is never published. Cleared
            // here because stopping the recorder can take seconds.
            if self.cfg.owner.version() != settings {
                self.forget();
                return Ok(Exit::Paused);
            }
            let raw = match raw {
                Continue(Some(f)) => f,
                Continue(None) => continue,
                Break(end) => return end,
            };
            self.hub.captured.fetch_add(1, Relaxed);
            if too_soon(last, eff) {
                self.hub.dropped_interval.fetch_add(1, Relaxed);
                pool.recycle(raw.raw);
                continue;
            }
            last = Some(Instant::now());

            let (w, h) = fit(raw.width, raw.height, self.cfg.max_edge, self.cfg.max_edge);
            let mut rgba = std::mem::take(&mut self.spare);
            if (w, h) == (raw.width, raw.height) {
                rgba.clear();
                rgba.extend_from_slice(&raw.raw);
            } else {
                resize_rgba(&mut self.resizer, (raw.width, raw.height, &raw.raw), (w, h), &mut rgba)?;
            }
            pool.recycle(raw.raw);

            let mut tiles = [0u64; TILES];
            hash_tiles(&rgba, w as usize, h as usize, &mut tiles);
            if self.prev.as_ref().is_some_and(|(pw, ph, pt)| (*pw, *ph) == (w, h) && *pt == tiles) {
                self.hub.unchanged.fetch_add(1, Relaxed);
                self.spare = rgba;
                continue;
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
        }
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
        let _demand = hub.join(100.0);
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

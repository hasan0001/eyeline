//! The one place frames live: the latest-frame slot, who wants capture to run,
//! and the counters /stats reports.

use crate::changes::Changes;
use crate::settings::Store;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

pub const TILE_COLS: usize = 32;
pub const TILE_ROWS: usize = 18;
pub const TILES: usize = TILE_COLS * TILE_ROWS;
/// How many published frames keep their tile hashes, so a client can name an
/// older frame in `after=` or `seq`.
pub const HISTORY: usize = 32;
const NO_LIMIT: f32 = 1000.0;
/// So many looks a second are asked for while somebody watches what changes, and so many it gets whatever the governor says.
/// With fewer than 15, a square that lights up is often seen when it is half lit, and told as something else, and on a busy
/// computer some come late.
pub const WATCHES: f32 = 30.0;
const LEAST: f32 = 20.0;
/// How long somebody who wants the newest picture waits for one that is there but was not made small yet.
const CATCHES_UP: Duration = Duration::from_millis(150);
/// How soon a wait for a frame notices that the owner paused.
const PAUSE_CHECK: Duration = Duration::from_millis(250);
/// What a client is told while no frame may leave.
pub const PAUSED: &str = "eyeline is paused by its owner";

pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Where a frame sits on the screen, in the units the input API uses.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScreenGeom {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

pub struct Frame {
    pub seq: u64,
    /// Working size, after the engine downscale.
    pub width: u32,
    pub height: u32,
    /// Tightly packed RGBA.
    pub rgba: Vec<u8>,
    /// One hash per tile of a fixed TILE_COLS x TILE_ROWS grid.
    pub tiles: Arc<[u64]>,
    pub screen: ScreenGeom,
}

/// What stays known about a frame after its pixels are gone.
#[derive(Clone)]
pub struct Meta {
    pub seq: u64,
    pub width: u32,
    pub height: u32,
    pub screen: ScreenGeom,
    tiles: Arc<[u64]>,
}

impl Frame {
    pub fn meta(&self) -> Meta {
        Meta { seq: self.seq, width: self.width, height: self.height, screen: self.screen, tiles: self.tiles.clone() }
    }

    /// Fraction of tiles that differ from `older`. No older frame counts as everything changed.
    pub fn change_since(&self, older: Option<&Meta>) -> f32 {
        older.map_or(1.0, |o| tile_change((o.width, o.height, &o.tiles), (self.width, self.height, &self.tiles)))
    }
}

fn tile_change(a: (u32, u32, &[u64]), b: (u32, u32, &[u64])) -> f32 {
    if (a.0, a.1) != (b.0, b.1) {
        return 1.0;
    }
    a.2.iter().zip(b.2).filter(|(x, y)| x != y).count() as f32 / TILES as f32
}

#[derive(Default)]
struct Slot {
    latest: Option<Arc<Frame>>,
    history: VecDeque<Meta>,
    /// The capture thread holds a newer picture than `latest`, which comes when its time has come, and somebody wants it now.
    is_owed: bool,
    is_asked: bool,
}

struct Entry {
    id: u64,
    fps: f32,
    /// Set for a demand that outlives its consumer: it ends at this instant.
    until: Option<Instant>,
    /// It wants to know what changes, and no pictures.
    watches: bool,
}

#[derive(Default)]
struct Demands {
    next_id: u64,
    list: Vec<Entry>,
}

impl Demands {
    fn prune(&mut self) {
        let now = Instant::now();
        self.list.retain(|e| e.until.is_none_or(|u| u > now));
    }

    /// The most that is asked for, by those who watch or by those who want pictures.
    fn most(&self, watches: bool) -> Option<f32> {
        self.list.iter().filter(|e| e.watches == watches).map(|e| e.fps).reduce(f32::max)
    }
}

pub struct Hub {
    owner: OnceLock<Arc<Store>>,
    slot: Mutex<Slot>,
    frames: Condvar,
    demand: Mutex<Demands>,
    demand_changed: Condvar,
    running: AtomicBool,
    /// Governor ceiling on capture fps, f32 bits.
    limit: AtomicU32,
    cpu_pct: AtomicU32,
    /// Why capture last stopped, for /stats. None while capture works.
    capture_error: Mutex<Option<String>>,
    pub captured: AtomicU64,
    pub dropped_interval: AtomicU64,
    pub unchanged: AtomicU64,
    pub published: AtomicU64,
    /// What has changed on the screen, while somebody watches.
    pub changes: Arc<Changes>,
}

/// Somebody watches what changes on the screen. Dropping it ends that, and all that was seen is forgotten with the last one.
pub struct Watch {
    changes: Arc<Changes>,
    _demand: Demand,
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.changes.end();
    }
}

/// A consumer's claim that capture should run at `fps`. Dropping it withdraws the claim.
pub struct Demand {
    hub: Arc<Hub>,
    id: u64,
    held: bool,
}

impl Hub {
    pub fn new() -> Arc<Hub> {
        Arc::new(Hub {
            owner: OnceLock::new(),
            slot: Mutex::default(),
            frames: Condvar::new(),
            demand: Mutex::default(),
            demand_changed: Condvar::new(),
            running: AtomicBool::new(false),
            limit: AtomicU32::new(NO_LIMIT.to_bits()),
            cpu_pct: AtomicU32::new(0),
            capture_error: Mutex::new(None),
            captured: AtomicU64::new(0),
            dropped_interval: AtomicU64::new(0),
            unchanged: AtomicU64::new(0),
            published: AtomicU64::new(0),
            changes: Arc::default(),
        })
    }

    /// Whose pause to obey. Only the first call counts.
    pub fn set_owner(&self, owner: Arc<Store>) {
        let _ = self.owner.set(owner);
    }

    /// Read from the owner's settings every time, so a pause holds before the capture thread sees it.
    pub fn paused(&self) -> bool {
        self.owner.get().is_some_and(|o| o.get().paused)
    }

    /// Store `frame` as the newest and return the frame it replaced.
    pub fn publish(&self, frame: Frame) -> Option<Arc<Frame>> {
        let meta = frame.meta();
        let old = {
            let mut s = lock(&self.slot);
            s.history.push_back(meta);
            if s.history.len() > HISTORY {
                s.history.pop_front();
            }
            s.latest.replace(Arc::new(frame))
        };
        self.published.fetch_add(1, Relaxed);
        self.settle();
        old
    }

    /// The capture thread holds a picture back that is newer than the newest one here. Says whether somebody wants it now.
    pub fn owes(&self) -> bool {
        let mut s = lock(&self.slot);
        s.is_owed = true;
        s.is_asked
    }

    /// The newest one here is the newest there is.
    pub fn settle(&self) {
        let mut s = lock(&self.slot);
        (s.is_owed, s.is_asked) = (false, false);
        drop(s);
        self.frames.notify_all();
    }

    /// Have the picture come at once that is held back, if there is one. For whoever wants to see how the screen looks now.
    pub fn catch_up(&self) {
        let mut s = lock(&self.slot);
        if s.is_owed {
            s.is_asked = true;
            drop(self.frames.wait_timeout_while(s, CATCHES_UP, |s| s.is_owed));
        }
    }

    /// Drop the pixels. Tile hashes stay so older frames can still be named.
    pub fn clear(&self) {
        lock(&self.slot).latest = None;
        self.settle();
    }

    /// The newest frame. None while paused.
    pub fn latest(&self) -> Option<Arc<Frame>> {
        if self.paused() { None } else { lock(&self.slot).latest.clone() }
    }

    /// The newest frame with `seq` above the given one, waiting up to `timeout` for it. A pause ends the wait.
    pub fn wait_after(&self, seq: u64, timeout: Duration) -> Option<Arc<Frame>> {
        let deadline = Instant::now() + timeout;
        let mut s = lock(&self.slot);
        loop {
            if self.paused() {
                return None;
            }
            if let Some(f) = s.latest.as_ref().filter(|f| f.seq > seq) {
                return Some(f.clone());
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return None;
            }
            s = self.frames.wait_timeout(s, left.min(PAUSE_CHECK)).unwrap_or_else(|e| e.into_inner()).0;
        }
    }

    /// Facts about frame `seq`, or about the newest published frame when `seq` is None.
    pub fn meta(&self, seq: Option<u64>) -> Option<Meta> {
        let s = lock(&self.slot);
        match seq {
            None => s.history.back().cloned(),
            Some(n) => s.history.iter().find(|m| m.seq == n).cloned(),
        }
    }

    /// Change of `frame` against frame `after`; everything changed when `after` is unknown.
    pub fn change_after(&self, after: u64, frame: &Frame) -> f32 {
        self.meta(Some(after))
            .map_or(1.0, |m| tile_change((m.width, m.height, &m.tiles), (frame.width, frame.height, &frame.tiles)))
    }

    pub fn join(self: &Arc<Self>, fps: f32) -> Demand {
        self.enter(fps, false)
    }

    /// Have what changes on the screen written down from now on, or rather from the first picture on (`Changes::has_looked`).
    pub fn watch(self: &Arc<Self>) -> Watch {
        self.changes.begin();
        Watch { changes: self.changes.clone(), _demand: self.enter(WATCHES, true) }
    }

    fn enter(self: &Arc<Self>, fps: f32, watches: bool) -> Demand {
        let id = {
            let mut d = lock(&self.demand);
            d.next_id += 1;
            let id = d.next_id;
            d.list.push(Entry { id, fps, until: None, watches });
            id
        };
        self.demand_changed.notify_all();
        Demand { hub: self.clone(), id, held: false }
    }

    /// Highest fps any consumer wants, or None when nobody wants capture.
    pub fn demanded_fps(&self) -> Option<f32> {
        let mut d = lock(&self.demand);
        d.prune();
        d.list.iter().map(|e| e.fps).reduce(f32::max)
    }

    /// How often a small picture is made, held under the governor's ceiling. None when nobody wants one.
    pub fn picture_fps(&self) -> Option<f32> {
        let mut d = lock(&self.demand);
        d.prune();
        d.most(false).map(|fps| fps.min(self.limit()))
    }

    /// How often it is looked at what changes. That costs little, and what is missed cannot be seen again.
    pub fn watch_fps(&self) -> Option<f32> {
        lock(&self.demand).most(true).map(|fps| fps.min(self.limit()).max(LEAST))
    }

    /// How many pictures a second the screen has to give. While somebody watches the governor has no say in it: it holds back only
    /// what is done with them, because for another rate a new recorder has to begin.
    pub fn effective_fps(&self) -> Option<f32> {
        let watches = lock(&self.demand).most(true);
        [self.picture_fps(), watches].into_iter().flatten().reduce(f32::max)
    }

    pub fn clients(&self) -> usize {
        let mut d = lock(&self.demand);
        d.prune();
        d.list.len()
    }

    /// Block until at least one consumer wants capture.
    pub fn wait_for_demand(&self) {
        let mut d = lock(&self.demand);
        loop {
            d.prune();
            if !d.list.is_empty() {
                return;
            }
            d = self.demand_changed.wait(d).unwrap_or_else(|e| e.into_inner());
        }
    }

    pub fn running(&self) -> bool {
        self.running.load(Relaxed)
    }
    pub fn set_running(&self, on: bool) {
        self.running.store(on, Relaxed);
    }
    pub fn limit(&self) -> f32 {
        f32::from_bits(self.limit.load(Relaxed))
    }
    pub fn set_limit(&self, fps: f32) {
        self.limit.store(fps.min(NO_LIMIT).to_bits(), Relaxed);
    }
    pub fn capture_error(&self) -> Option<String> {
        lock(&self.capture_error).clone()
    }
    pub fn set_capture_error(&self, error: Option<String>) {
        *lock(&self.capture_error) = error;
    }
    pub fn cpu_pct(&self) -> f32 {
        f32::from_bits(self.cpu_pct.load(Relaxed))
    }
    pub fn set_cpu_pct(&self, pct: f32) {
        self.cpu_pct.store(pct.to_bits(), Relaxed);
    }
}

impl Demand {
    pub fn set_fps(&self, fps: f32) {
        if let Some(e) = lock(&self.hub.demand).list.iter_mut().find(|e| e.id == self.id) {
            e.fps = fps;
        }
    }

    /// Keep this demand alive for `d` more, then let it lapse on its own.
    pub fn hold_for(mut self, d: Duration) {
        if let Some(e) = lock(&self.hub.demand).list.iter_mut().find(|e| e.id == self.id) {
            e.until = Some(Instant::now() + d);
        }
        self.held = true;
    }
}

impl Drop for Demand {
    fn drop(&mut self) {
        if !self.held {
            lock(&self.hub.demand).list.retain(|e| e.id != self.id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(seq: u64, tiles: Vec<u64>) -> Frame {
        Frame { seq, width: 64, height: 36, rgba: Vec::new(), tiles: tiles.into(), screen: ScreenGeom::default() }
    }

    #[test]
    fn change_is_the_fraction_of_differing_tiles() {
        let a = frame(1, vec![0; TILES]);
        let mut t = vec![0; TILES];
        t[0] = 9;
        t[1] = 9;
        let b = frame(2, t);
        assert_eq!(a.change_since(None), 1.0);
        assert_eq!(b.change_since(Some(&a.meta())), 2.0 / TILES as f32);
        assert_eq!(a.change_since(Some(&a.meta())), 0.0);
    }

    #[test]
    fn demand_lives_until_dropped_or_its_hold_lapses() {
        let hub = Hub::new();
        assert_eq!(hub.demanded_fps(), None);
        let a = hub.join(1.0);
        let b = hub.join(4.0);
        assert_eq!(hub.demanded_fps(), Some(4.0));
        drop(b);
        assert_eq!(hub.demanded_fps(), Some(1.0));
        a.hold_for(Duration::from_millis(30));
        assert_eq!(hub.clients(), 1);
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(hub.clients(), 0);
    }

    #[test]
    fn a_pause_hides_the_newest_frame_and_ends_a_wait_in_progress() {
        let path = crate::settings::tests::temp("hub-pause");
        let (hub, owner) = (Hub::new(), Store::open(path.clone()).unwrap());
        hub.set_owner(owner.clone());
        hub.publish(frame(1, vec![0; TILES]));
        assert_eq!(hub.latest().map(|f| f.seq), Some(1));

        let waiter = {
            let hub = hub.clone();
            std::thread::spawn(move || (hub.wait_after(1, Duration::from_secs(10)).is_none(), Instant::now()))
        };
        std::thread::sleep(Duration::from_millis(50));
        let paused_at = Instant::now();
        owner.update(|s| s.paused = true).unwrap();
        assert!(hub.latest().is_none() && hub.wait_after(0, Duration::from_secs(10)).is_none());
        let (nothing, ended_at) = waiter.join().unwrap();
        assert!(nothing && ended_at - paused_at < Duration::from_millis(500), "{:?}", ended_at - paused_at);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn the_capture_error_is_kept_until_it_is_cleared() {
        let hub = Hub::new();
        assert_eq!(hub.capture_error(), None);
        hub.set_capture_error(Some("no permission".into()));
        assert_eq!(hub.capture_error().as_deref(), Some("no permission"));
        hub.set_capture_error(None);
        assert_eq!(hub.capture_error(), None);
    }

    #[test]
    fn history_survives_clear_and_names_old_frames() {
        let hub = Hub::new();
        hub.publish(frame(1, vec![0; TILES]));
        let mut t = vec![0; TILES];
        t[5] = 1;
        let newer = frame(2, t);
        hub.publish(frame(2, newer.tiles.to_vec()));
        hub.clear();
        assert!(hub.latest().is_none());
        assert_eq!(hub.meta(None).map(|m| m.seq), Some(2));
        assert_eq!(hub.change_after(1, &newer), 1.0 / TILES as f32);
        assert_eq!(hub.change_after(99, &newer), 1.0);
    }
}

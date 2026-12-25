//! The live screen: one hardware-encoded H.264 stream shared by every viewer. The screen is
//! captured and encoded only while somebody watches. Frames stay on the GPU until they are
//! compressed, so a viewer costs little CPU and no raw pixels.

#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
use mac::Source;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod nv12;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use self::windows::Source;

use crate::hub::lock;
use crate::rank::{Rank, this_thread};
use crate::settings::Store;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// How long pause, a new viewer or the last viewer leaving may go unnoticed.
const TICK: Duration = Duration::from_millis(100);
/// A still screen produces no frames. Repeat the last one this often, so a viewer can tell a
/// quiet screen from a broken stream.
const HEARTBEAT: Duration = Duration::from_millis(500);
/// Frames a slow viewer may fall behind before it skips ahead to the next complete picture.
const BACKLOG: usize = 30;

#[derive(Clone, Copy, Debug)]
pub struct Config {
    pub monitor: usize,
    pub fps: u32,
    /// Longest side of the video. The screen is never enlarged.
    pub max_edge: u32,
    pub bits_per_second: u32,
}

/// One compressed picture: H.264 in Annex B form. A `key` unit carries its own SPS and PPS, so
/// decoding can start there.
#[derive(Clone, Debug)]
pub struct Unit {
    pub data: Arc<[u8]>,
    pub key: bool,
    /// When the picture was taken, on this stream's clock.
    pub micros: u64,
    pub width: u32,
    pub height: u32,
}

struct Viewer {
    id: u64,
    tx: SyncSender<Unit>,
    /// Set until the viewer has been given a key unit it can start from.
    lost: bool,
}

#[derive(Default)]
struct Viewers {
    next_id: u64,
    list: Vec<Viewer>,
}

pub struct Live {
    viewers: Mutex<Viewers>,
    arrived: Condvar,
    want_key: AtomicBool,
    error: Mutex<Option<String>>,
    pub units: AtomicU64,
    pub bytes: AtomicU64,
}

/// A place in the audience. Dropping it leaves.
pub struct Watch {
    live: Arc<Live>,
    id: u64,
    units: Receiver<Unit>,
    /// A pause cut pictures out, so the next one has to be a key unit.
    cut: bool,
}

impl Live {
    pub fn spawn(cfg: Config, owner: Arc<Store>) -> Arc<Live> {
        let live = Live::idle();
        let mine = live.clone();
        let show = move || {
            this_thread(Rank::Looks);
            run(&mine, cfg, &owner)
        };
        thread::Builder::new().name("live".into()).spawn(show).expect("spawn live thread");
        live
    }

    /// Without the thread that captures the screen.
    pub fn idle() -> Arc<Live> {
        Arc::new(Live {
            viewers: Mutex::default(),
            arrived: Condvar::new(),
            want_key: AtomicBool::new(false),
            error: Mutex::new(None),
            units: AtomicU64::new(0),
            bytes: AtomicU64::new(0),
        })
    }

    pub fn watch(self: &Arc<Self>) -> Watch {
        let (tx, units) = sync_channel(BACKLOG);
        let id = {
            let mut v = lock(&self.viewers);
            v.next_id += 1;
            let id = v.next_id;
            v.list.push(Viewer { id, tx, lost: true });
            id
        };
        self.want_key.store(true, SeqCst);
        self.arrived.notify_all();
        Watch { live: self.clone(), id, units, cut: false }
    }

    /// Make the next picture one that decoding can start from.
    pub fn ask_key(&self) {
        self.want_key.store(true, SeqCst);
    }

    pub fn viewers(&self) -> usize {
        lock(&self.viewers).list.len()
    }

    /// Why no picture is coming, if that is known.
    pub fn error(&self) -> Option<String> {
        lock(&self.error).clone()
    }

    /// Hand `unit` to every viewer. One that cannot keep up loses pictures, never delays others,
    /// and starts again at a key unit, because the pictures in between cannot be decoded alone.
    pub fn publish(&self, unit: Unit) {
        self.units.fetch_add(1, SeqCst);
        self.bytes.fetch_add(unit.data.len() as u64, SeqCst);
        let mut ask_key = false;
        for v in &mut lock(&self.viewers).list {
            if v.lost && !unit.key {
                ask_key = true;
                continue;
            }
            v.lost = matches!(v.tx.try_send(unit.clone()), Err(TrySendError::Full(_)));
            ask_key |= v.lost;
        }
        if ask_key {
            self.want_key.store(true, SeqCst);
        }
    }

    fn wait_for_viewer(&self) {
        let mut v = lock(&self.viewers);
        while v.list.is_empty() {
            v = self.arrived.wait(v).unwrap_or_else(|e| e.into_inner());
        }
    }
}

impl Watch {
    /// The next picture to show. Pictures on their way when the owner pauses are dropped, because
    /// stopping the recorder takes a moment.
    pub fn next(&mut self, wait: Duration, owner: &Store) -> Result<Unit, RecvTimeoutError> {
        let until = Instant::now() + wait;
        loop {
            let unit = self.units.recv_timeout(until.saturating_duration_since(Instant::now()))?;
            if owner.get().paused {
                self.cut = true;
            } else if self.cut && !unit.key {
                self.live.ask_key();
            } else {
                self.cut = false;
                return Ok(unit);
            }
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        lock(&self.live.viewers).list.retain(|v| v.id != self.id);
    }
}

fn run(live: &Arc<Live>, cfg: Config, owner: &Store) {
    loop {
        live.wait_for_viewer();
        if owner.get().paused {
            thread::sleep(TICK);
            continue;
        }
        let result = Source::start(cfg, live.clone()).and_then(|source| feed(live, owner, &source));
        let failed = result.is_err();
        *lock(&live.error) = result.err();
        if failed {
            thread::sleep(Duration::from_secs(2));
        }
    }
}

/// Keep the stream alive until nobody watches, the owner pauses, it has to be opened again, or it breaks.
fn feed(live: &Live, owner: &Store, source: &Source) -> Result<(), String> {
    let (mut seen, mut last_unit) = (live.units.load(SeqCst), Instant::now());
    while live.viewers() > 0 && !owner.get().paused {
        thread::sleep(TICK);
        if let Some(end) = source.end() {
            return end;
        }
        let units = live.units.load(SeqCst);
        if units != seen {
            (seen, last_unit) = (units, Instant::now());
            *lock(&live.error) = None;
        }
        if live.want_key.load(SeqCst) || last_unit.elapsed() >= HEARTBEAT {
            source.repeat()?;
        }
    }
    Ok(())
}

/// There is no live video on Linux yet.
#[cfg(not(any(target_os = "macos", windows)))]
struct Source;

#[cfg(not(any(target_os = "macos", windows)))]
impl Source {
    fn start(_: Config, _: Arc<Live>) -> Result<Source, String> {
        Err("live video is not available on this system yet".into())
    }
    fn end(&self) -> Option<Result<(), String>> {
        None
    }
    fn repeat(&self) -> Result<(), String> {
        Ok(())
    }
}

/// The size of the video: `screen` made to fit inside `max_edge`, with even sides as H.264 needs.
#[cfg_attr(not(any(target_os = "macos", windows)), allow(dead_code))]
fn video_size(screen: (u32, u32), max_edge: u32) -> (u32, u32) {
    let (w, h) = crate::encode::fit(screen.0, screen.1, max_edge, max_edge);
    ((w & !1).max(2), (h & !1).max(2))
}

/// Turn length-prefixed NAL units, as Apple's encoder writes them, into Annex B. `None` when
/// the lengths do not add up.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn annex_b(parameter_sets: &[&[u8]], avcc: &[u8]) -> Option<Vec<u8>> {
    const START: [u8; 4] = [0, 0, 0, 1];
    let mut out = Vec::with_capacity(avcc.len() + 64);
    for set in parameter_sets {
        out.extend_from_slice(&START);
        out.extend_from_slice(set);
    }
    let mut rest = avcc;
    while !rest.is_empty() {
        let (len, tail) = rest.split_first_chunk::<4>()?;
        let (nal, tail) = tail.split_at_checked(u32::from_be_bytes(*len) as usize)?;
        out.extend_from_slice(&START);
        out.extend_from_slice(nal);
        rest = tail;
    }
    Some(out)
}

/// Whether length-prefixed NAL units hold a picture that decodes on its own (IDR, type 5).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn is_key(avcc: &[u8]) -> bool {
    let mut rest = avcc;
    while let Some((len, tail)) = rest.split_first_chunk::<4>() {
        let Some((nal, tail)) = tail.split_at_checked(u32::from_be_bytes(*len) as usize) else { return false };
        if nal.first().is_some_and(|b| b & 0x1f == 5) {
            return true;
        }
        rest = tail;
    }
    false
}

/// Whether decoding can start at this picture, which is in Annex B already, as the encoders of Windows write it. Then it
/// also gets the parameter sets, unless it has them: some encoders tell them once and apart, and here they are in
/// what `header` gives.
#[cfg_attr(not(windows), allow(dead_code))]
fn startable(mut unit: Vec<u8>, header: impl FnOnce() -> Vec<u8>) -> (Vec<u8>, bool) {
    let mut has_sets = false;
    for start in unit.array_windows::<4>() {
        let [0, 0, 1, kind] = start else { continue };
        match kind & 0x1f {
            7 => has_sets = true,
            5 => {
                if !has_sets {
                    unit.splice(0..0, header());
                }
                return (unit, true);
            }
            1 => break,
            _ => {}
        }
    }
    (unit, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit(n: u64, key: bool) -> Unit {
        Unit { data: Arc::from([n as u8]), key, micros: n, width: 2, height: 2 }
    }

    fn got(w: &Watch) -> Vec<u64> {
        w.units.try_iter().map(|u| u.micros).collect()
    }

    #[test]
    fn a_viewer_starts_at_a_complete_picture_and_asks_for_one() {
        let live = Live::idle();
        let w = live.watch();
        assert!(live.want_key.swap(false, SeqCst));
        live.publish(unit(1, false));
        assert!(live.want_key.load(SeqCst), "still nothing to start from");
        live.publish(unit(2, true));
        live.publish(unit(3, false));
        assert_eq!(got(&w), [2, 3]);
    }

    #[test]
    fn a_slow_viewer_skips_to_the_next_complete_picture_without_holding_up_the_others() {
        let live = Live::idle();
        let (slow, quick) = (live.watch(), live.watch());
        live.publish(unit(0, true));
        for n in 1..=BACKLOG as u64 + 5 {
            live.publish(unit(n, false));
            assert_eq!(got(&quick).last(), Some(&n));
        }
        assert_eq!(got(&slow).len(), BACKLOG);
        live.publish(unit(100, false));
        assert!(got(&slow).is_empty(), "a picture that depends on missing ones is never sent");
        live.publish(unit(101, true));
        assert_eq!(got(&slow), [101]);
    }

    #[test]
    fn leaving_ends_the_audience() {
        let live = Live::idle();
        let w = live.watch();
        assert_eq!(live.viewers(), 1);
        drop(w);
        assert_eq!(live.viewers(), 0);
    }

    #[test]
    fn encoder_output_becomes_annex_b_and_a_cut_off_unit_is_refused() {
        let avcc = [0, 0, 0, 2, 0x65, 9, 0, 0, 0, 1, 0x41];
        assert_eq!(
            annex_b(&[&[0x67, 1], &[0x68]], &avcc).unwrap(),
            [0, 0, 0, 1, 0x67, 1, 0, 0, 0, 1, 0x68, 0, 0, 0, 1, 0x65, 9, 0, 0, 0, 1, 0x41]
        );
        assert!(is_key(&avcc) && !is_key(&[0, 0, 0, 1, 0x41]));
        assert_eq!(annex_b(&[], &[0, 0, 0, 9, 1]), None);
        assert_eq!(annex_b(&[], &[0, 0]), None);
    }

    #[test]
    fn a_picture_to_start_from_always_brings_its_parameter_sets() {
        let sets = || vec![0, 0, 0, 1, 0x67, 1, 0, 0, 0, 1, 0x68, 2];
        let (alone, whole) = (vec![0, 0, 0, 1, 9, 16, 0, 0, 1, 0x65, 8], [sets(), vec![0, 0, 1, 0x65, 8]].concat());
        assert_eq!(startable(alone.clone(), sets), ([sets(), alone].concat(), true));
        assert_eq!(startable(whole.clone(), || panic!("it has them")), (whole, true));
        let next = vec![0, 0, 0, 1, 0x41, 0, 0, 1, 0x65];
        assert_eq!(startable(next.clone(), || panic!("nobody can start there")), (next, false));
        assert_eq!(startable(Vec::new(), sets), (Vec::new(), false));
    }

    #[test]
    fn the_video_keeps_the_screen_shape_with_even_sides_and_is_never_enlarged() {
        assert_eq!(video_size((1920, 1080), 1920), (1920, 1080));
        assert_eq!(video_size((3024, 1964), 1920), (1920, 1246));
        assert_eq!(video_size((1366, 767), 1920), (1366, 766));
    }
}

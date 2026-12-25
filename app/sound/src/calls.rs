//! Whether another program has a microphone open, such as Discord or Zoom in a call, or one that takes dictation. Then what the
//! person says is for that one. The system tells it when that changes, so it costs nothing meanwhile, and it hears nothing of
//! it.

#[cfg(any(target_os = "linux", all(test, unix)))]
mod pulse;
#[cfg(windows)]
mod sessions;

use parts::Tell;
use std::time::{Duration, Instant};

/// A call begins with a short try of the microphone, and goes through other devices without having ended.
const BEGINS: Duration = Duration::from_millis(300);
const ENDS: Duration = Duration::from_secs(2);
/// When the system could not be asked, it is asked again after so long.
const AGAIN: Duration = Duration::from_secs(30);

/// From now on `tell` hears when a call has begun and when it is over. Where that cannot be found out, it hears nothing.
#[cfg(any(target_os = "linux", windows))]
pub fn watch(tell: Tell<bool>) {
    #[cfg(target_os = "linux")]
    let programs = pulse::Pulse::here;
    #[cfg(windows)]
    let programs = || Some(sessions::Sessions::new());
    // Without the thread it is as if there were never a call.
    let _ = std::thread::Builder::new().name("calls".into()).spawn(move || {
        let Some(mut programs) = programs() else { return };
        let mut calls = Calls::default();
        loop {
            calls.follow(&mut programs, &tell);
        }
    });
}

/// The programs that listen, as the system knows them.
trait Programs {
    /// Waits until something may have changed, but no longer than this. True while another program listens.
    fn wait(&mut self, longest: Option<Duration>) -> bool;
}

#[derive(Default)]
struct Calls {
    is_on: bool,
    /// Then it is no longer what it was, if nothing changes until then.
    turns: Option<Instant>,
}

impl Calls {
    fn follow(&mut self, programs: &mut impl Programs, tell: &Tell<bool>) {
        let listens = programs.wait(self.turns.map(|at| at.saturating_duration_since(Instant::now())));
        if let Some(is_on) = self.hear(listens, Instant::now()) {
            tell(is_on);
        }
    }

    /// `listens`: another program has a microphone open now. Gives whether they are in a call, when that has changed.
    fn hear(&mut self, listens: bool, now: Instant) -> Option<bool> {
        if listens == self.is_on {
            self.turns = None;
            return None;
        }
        let at = *self.turns.get_or_insert(now + if listens { BEGINS } else { ENDS });
        if now < at {
            return None;
        }
        (self.is_on, self.turns) = (listens, None);
        Some(listens)
    }
}

/// The file of the program in what Windows calls a session:
/// `{0.0.1.00000000}.{microphone}|\Device\HarddiskVolume3\Discord\Discord.exe%b{group}|1%b4711`.
#[cfg(any(windows, test))]
fn program_in(session: &str) -> &str {
    let place = session.split('|').nth(1).unwrap_or_default();
    let place = place.split("%b").next().unwrap_or_default();
    place.rsplit('\\').next().unwrap_or_default()
}

/// Eyeline itself does not count, nor do those parts of Windows that wait for a command all day. `program` is the name of its
/// file.
fn counts(program: &str, process: Option<u32>) -> bool {
    const WAIT_ALL_DAY: [&str; 3] = ["speechruntime.exe", "voiceaccess.exe", "livecaptions.exe"];
    let program = program.to_lowercase();
    process != Some(std::process::id()) && !program.starts_with("eyeline") && !WAIT_ALL_DAY.contains(&program.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_try_is_no_call_and_a_new_device_does_not_end_one() {
        let start = Instant::now();
        let mut calls = Calls::default();
        let mut told = Vec::new();
        let events =
            [(0, true), (200, false), (900, true), (1_100, true), (1_201, true), (5_000, false), (6_900, true)];
        for (at, listens) in
            events.into_iter().chain([(9_000, false), (10_900, false), (11_001, false), (12_000, false)])
        {
            told.extend(calls.hear(listens, start + Duration::from_millis(at)).map(|is_on| (at, is_on)));
        }
        assert_eq!(told, [(1_201, true), (11_001, false)]);
    }

    /// At rest it waits for the system and for nothing else.
    #[test]
    fn it_wakes_only_when_something_changes_or_turns() {
        struct Fake(Vec<bool>, Vec<Option<Duration>>);
        impl Programs for Fake {
            fn wait(&mut self, longest: Option<Duration>) -> bool {
                self.1.push(longest);
                std::thread::sleep(longest.unwrap_or_default());
                self.0.pop().expect("nobody waits so often")
            }
        }
        let (tell, told) = std::sync::mpsc::channel();
        let tell: Tell<bool> = std::sync::Arc::new(move |is_on| tell.send(is_on).expect("somebody hears it"));
        let (mut calls, mut programs) = (Calls::default(), Fake(vec![true, true, true, false], Vec::new()));
        (0..4).for_each(|_| calls.follow(&mut programs, &tell));
        assert_eq!(told.try_iter().collect::<Vec<_>>(), [true]);
        let [first, second, third, last] = programs.1[..] else { panic!("four times") };
        assert!(first.is_none() && second.is_none() && last.is_none());
        assert!(third.is_some_and(|longest| longest <= BEGINS));
    }

    /// `EYELINE_CALLER`: a program that listens to a microphone for two seconds and ends.
    #[cfg(any(target_os = "linux", windows))]
    #[test]
    #[ignore = "needs another program and a microphone"]
    fn the_system_tells_when_another_program_listens() {
        let caller = std::env::var_os("EYELINE_CALLER").expect("EYELINE_CALLER");
        let (tell, told) = std::sync::mpsc::channel();
        watch(std::sync::Arc::new(move |is_on| tell.send(is_on).expect("somebody hears it")));
        assert!(told.recv_timeout(Duration::from_secs(1)).is_err(), "nobody listens now");
        let mut program = std::process::Command::new(caller).spawn().expect("it starts");
        assert_eq!(told.recv_timeout(Duration::from_secs(4)), Ok(true));
        assert!(program.wait().expect("it ends").success());
        let start = Instant::now();
        assert_eq!(told.recv_timeout(Duration::from_secs(4)), Ok(false));
        assert!(start.elapsed() > ENDS - BEGINS);
    }

    #[test]
    fn itself_and_what_waits_all_day_are_no_call() {
        assert!(counts("Discord.exe", Some(1)) && counts("zoom", None) && counts("", None));
        assert!(!counts("Discord.exe", Some(std::process::id())));
        assert!(!counts("eyeline-eye", Some(1)) && !counts("SpeechRuntime.exe", Some(1)));
    }

    #[test]
    fn knows_the_program_of_a_session() {
        let session = r"{0.0.1.00000000}.{0c8f}|\Device\HarddiskVolume3\Users\me\Discord\Discord.exe%b{0000}|1%b4711";
        assert_eq!(program_in(session), "Discord.exe");
        assert!(program_in("{0.0.1.00000000}.{0c8f}|#%b{0000}|1%b#") == "#" && program_in("").is_empty());
    }
}

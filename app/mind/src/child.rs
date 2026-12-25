//! An AI's program: one JSON value on each line, in both directions. It never outlives Eyeline, also when Eyeline crashes
//! or is killed, and neither does what it has started.

#[cfg_attr(unix, path = "child/unix.rs")]
#[cfg_attr(windows, path = "child/windows.rs")]
mod system;

use crate::running::Event;
use serde_json::Value;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::process::{self, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;
use system::Leash;

/// Whether anybody still wants to hear a program.
#[derive(Clone)]
pub(crate) struct Life(Arc<AtomicBool>);

impl Life {
    pub fn goes_on(&self) -> bool {
        self.0.load(SeqCst)
    }
}

/// What goes when a program is ended: everything that it has started, or only what it consists of itself. A browser that it
/// has opened is the person's own.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Ends {
    All,
    Itself,
}

/// Holds a program until it is pulled, or the program has ended by itself.
#[derive(Clone)]
struct Held(Arc<Mutex<Option<Leash>>>);

impl Held {
    fn take(&self) -> Option<Leash> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).take()
    }

    fn pull(&self) {
        if let Some(leash) = self.take() {
            leash.pull();
        }
    }

    fn let_go(&self) {
        if let Some(leash) = self.take() {
            leash.let_go();
        }
    }
}

fn start(mut command: Command, ends: Ends) -> io::Result<(process::Child, Held)> {
    system::prepare(&mut command);
    let mut program = command.spawn()?;
    match Leash::on(&program, ends) {
        Ok(leash) => Ok((program, Held(Arc::new(Mutex::new(Some(leash)))))),
        Err(why) => {
            let _ = program.kill();
            let _ = program.wait();
            Err(why)
        }
    }
}

/// Ends its program when it is dropped, with all that it has started. Nothing more is heard from it then.
pub(crate) struct Child {
    life: Life,
    input: Sender<Vec<u8>>,
    leash: Held,
}

impl Child {
    /// What it says comes to `queue`.
    pub fn start(command: Command, queue: &Sender<Event>) -> io::Result<Child> {
        Child::that_ends(Ends::All, command, queue)
    }

    pub fn that_ends(ends: Ends, mut command: Command, queue: &Sender<Event>) -> io::Result<Child> {
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        let (mut program, leash) = start(command, ends)?;
        let (Some(mut stdin), Some(stdout)) = (program.stdin.take(), program.stdout.take()) else {
            return Err(io::Error::other("it has no input or output"));
        };

        // A picture is larger than the pipe, so writing waits until the program reads. Nobody else must wait with it.
        let (input, lines) = mpsc::channel::<Vec<u8>>();
        thread::spawn(move || {
            for line in lines {
                if stdin.write_all(&line).and_then(|()| stdin.flush()).is_err() {
                    break;
                }
            }
        });

        let life = Life(Arc::new(AtomicBool::new(true)));
        let (mine, queue) = (life.clone(), queue.clone());
        thread::spawn(move || {
            for line in BufReader::new(stdout).split(b'\n') {
                let Ok(line) = line else { break };
                let Ok(said) = serde_json::from_slice(&line) else { continue };
                if queue.send(Event::Said(mine.clone(), said)).is_err() {
                    break;
                }
            }
            let _ = queue.send(Event::Ended(mine));
        });

        let rest = leash.clone();
        thread::spawn(move || {
            let _ = program.wait();
            rest.let_go();
        });
        Ok(Child { life, input, leash })
    }

    pub fn write(&self, line: &Value) {
        let mut line = line.to_string().into_bytes();
        line.push(b'\n');
        // Fails when the program is gone, which `Event::Ended` tells.
        let _ = self.input.send(line);
    }

    /// There is nothing more to say to it. It can end by itself, and save before that what it wants to keep.
    pub fn say_goodbye(&mut self) {
        self.input = mpsc::channel().0;
    }
}

impl Drop for Child {
    fn drop(&mut self) {
        self.life.0.store(false, SeqCst);
        self.leash.pull();
    }
}

/// A program that does one thing and ends. When this is dropped before that, the program ends, and nobody is told.
pub(crate) struct Once {
    life: Life,
    leash: Held,
    /// Some ask for a word, such as a code. It stays open, and nobody writes one.
    _input: Option<ChildStdin>,
}

impl Once {
    /// `done` is told what it has written, if its output is piped, or None when it has failed or taken longer than this.
    pub fn start(
        mut command: Command,
        ends: Ends,
        longest: Duration,
        done: impl FnOnce(Option<Vec<u8>>) + Send + 'static,
    ) -> io::Result<Once> {
        command.stdin(Stdio::piped()).stderr(Stdio::null());
        let (mut program, leash) = start(command, ends)?;
        let (input, output) = (program.stdin.take(), program.stdout.take());
        let (tell, told) = mpsc::channel();
        let rest = leash.clone();
        thread::spawn(move || {
            let mut said = Vec::new();
            let is_read = output.is_none_or(|mut output| output.read_to_end(&mut said).is_ok());
            let is_well = program.wait().is_ok_and(|end| end.success());
            rest.let_go();
            let _ = tell.send((is_read && is_well).then_some(said));
        });
        let life = Life(Arc::new(AtomicBool::new(true)));
        let (mine, rest) = (life.clone(), leash.clone());
        thread::spawn(move || {
            let said = told.recv_timeout(longest).unwrap_or_else(|_| {
                rest.pull();
                None
            });
            if mine.goes_on() {
                done(said);
            }
        });
        Ok(Once { life, leash, _input: input })
    }
}

impl Drop for Once {
    fn drop(&mut self) {
        self.life.0.store(false, SeqCst);
        self.leash.pull();
    }
}

/// What a program writes until it ends. None when it fails or takes longer than this.
pub(crate) fn output(mut command: Command, longest: Duration) -> Option<Vec<u8>> {
    let (tell, told) = mpsc::channel();
    command.stdout(Stdio::piped());
    let _running = Once::start(command, Ends::All, longest, move |said| drop(tell.send(said))).ok()?;
    told.recv().ok()?
}

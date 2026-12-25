//! Eyeline is started although it is open: then the eye that is there shows itself.
//!
//! The open one waits at a port of this computer, which costs nothing, and keeps the number with a secret word in Eyeline's
//! folder. Only who can read that folder can call it, so no page in a browser can make the eye hop.

use crate::state::News;
use parts::Tell;
use std::hash::{BuildHasher, RandomState};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::time::Duration;

const FILE: &str = "eye.call";
const LIMIT: Duration = Duration::from_secs(1);

/// Tells `News::Again` whenever Eyeline is started again, for as long as this program lives. Only the one that has the lock
/// may call it.
pub fn listen(folder: &Path, tell: Tell<News>) -> io::Result<()> {
    let door = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    // Every hasher of the standard library starts from random numbers of the system.
    let word = [RandomState::new(), RandomState::new()].map(|one| format!("{:016x}", one.hash_one(0))).concat();
    write(folder, &format!("{} {word}\n", door.local_addr()?.port()))?;
    std::thread::Builder::new().name("again".into()).spawn(move || {
        for caller in door.incoming() {
            match caller {
                Ok(caller) if is_right(&caller, &word) => {
                    tell(News::Again);
                    let _ = (&caller).write_all(b"ok\n");
                }
                Ok(_) => {}
                // Too many open files, for example. It must not try again without a pause.
                Err(_) => std::thread::sleep(LIMIT),
            }
        }
    })?;
    Ok(())
}

/// Calls the eye that is open. False when nobody has answered.
pub fn call(folder: &Path) -> bool {
    let ask = || -> Option<bool> {
        let text = std::fs::read_to_string(folder.join(FILE)).ok()?;
        let (port, word) = text.trim().split_once(' ')?;
        let there = SocketAddr::from((Ipv4Addr::LOCALHOST, port.parse().ok()?));
        let mut line = TcpStream::connect_timeout(&there, LIMIT).ok()?;
        line.set_read_timeout(Some(LIMIT)).ok()?;
        line.set_write_timeout(Some(LIMIT)).ok()?;
        super::let_the_other_forward();
        line.write_all(format!("{word}\n").as_bytes()).ok()?;
        let mut answer = [0; 3];
        line.read_exact(&mut answer).ok()?;
        Some(&answer == b"ok\n")
    };
    ask().unwrap_or(false)
}

fn is_right(caller: &TcpStream, word: &str) -> bool {
    let _ = caller.set_read_timeout(Some(LIMIT));
    let _ = caller.set_write_timeout(Some(LIMIT));
    let mut line = String::new();
    // No longer than the right one, whoever calls.
    let read = BufReader::new(caller.take(word.len() as u64 + 1)).read_line(&mut line);
    read.is_ok() && line.strip_suffix('\n') == Some(word)
}

/// All of it or nothing, and for nobody else to read.
fn write(folder: &Path, text: &str) -> io::Result<()> {
    let new = folder.join(format!(".{FILE}.{}", std::process::id()));
    let _ = std::fs::remove_file(&new);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let written = options.open(&new).and_then(|mut file| file.write_all(text.as_bytes()));
    let done = written.and_then(|()| std::fs::rename(&new, folder.join(FILE)));
    if done.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex, mpsc};

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Folder {
            let folder = std::env::temp_dir().join(format!("eyeline-again-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&folder).expect("a folder");
            Folder(folder)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn listening(folder: &Folder) -> mpsc::Receiver<News> {
        let (send, receive) = mpsc::channel();
        let send = Mutex::new(send);
        let tell: Tell<News> = Arc::new(move |news| {
            let _ = send.lock().expect("not broken").send(news);
        });
        listen(&folder.0, tell).expect("it listens");
        receive
    }

    #[test]
    fn the_open_eye_hears_that_it_is_called() {
        let folder = Folder::new("heard");
        let news = listening(&folder);
        for _ in 0..2 {
            assert!(call(&folder.0));
            assert_eq!(news.recv_timeout(LIMIT), Ok(News::Again));
        }
    }

    #[test]
    fn nobody_answers_when_no_eye_is_open() {
        let folder = Folder::new("nobody");
        assert!(!call(&folder.0));
        // The last one has left its number behind, and something else may be there now, or nothing.
        let free = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).and_then(|door| door.local_addr()).expect("a port");
        write(&folder.0, &format!("{} abc\n", free.port())).expect("it is written");
        assert!(!call(&folder.0));
    }

    #[test]
    fn whoever_does_not_know_the_word_is_not_heard() {
        let folder = Folder::new("word");
        let news = listening(&folder);
        let text = std::fs::read_to_string(folder.0.join(FILE)).expect("the number");
        let port: u16 = text.split(' ').next().and_then(|port| port.parse().ok()).expect("a port");
        let mut line = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).expect("it is open");
        line.write_all(b"POST / HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").expect("it takes it");
        assert!(news.recv_timeout(Duration::from_millis(300)).is_err());
        // And the next one is heard all the same.
        assert!(call(&folder.0));
    }

    #[cfg(unix)]
    #[test]
    fn nobody_else_can_read_the_word() {
        use std::os::unix::fs::PermissionsExt;
        let folder = Folder::new("read");
        let _news = listening(&folder);
        let mode = std::fs::metadata(folder.0.join(FILE)).expect("it is there").permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}

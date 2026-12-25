//! Opening the owner's window, and what a second start does.
//!
//! macOS does not start an app again while it runs, so an engine that lived inside the app's own
//! process would swallow every later double-click. The app therefore starts the engine as a
//! process of its own, opens the page and ends. The next double-click finds the engine.

use crate::control::{key_file, proof};
use crate::token::{random_token, state_file, write_private_file};
use serde_json::Value;
use std::fs::OpenOptions;
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::process::{Command, Stdio, exit};
use std::thread;
use std::time::{Duration, Instant};

const START_LIMIT: Duration = Duration::from_secs(10);
const HELLO_LIMIT: Duration = Duration::from_secs(2);
const MAX_HELLO: usize = 4096;

/// Whether this is the program inside a macOS app bundle.
pub fn in_app_bundle() -> bool {
    std::env::current_exe().is_ok_and(|exe| exe.parent().is_some_and(|dir| dir.ends_with("Contents/MacOS")))
}

/// Show the window, starting an engine with `args` when none runs at `host` yet.
pub fn open_window(host: &str, args: &[String]) -> ! {
    if let Some(key) = running_key(host) {
        show(host, &key);
        exit(0);
    }
    let engine = state_file("log").and_then(|log| {
        write_private_file(&log, "")?;
        let mut command = Command::new(std::env::current_exe()?);
        command.args(args.iter().filter(|a| *a != "--window")).arg("--background");
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(OpenOptions::new().append(true).open(&log)?);
        outlive_us(&mut command);
        Ok((command.spawn()?, log))
    });
    let (mut engine, log) = engine.unwrap_or_else(|e| fail(&format!("the engine could not be started: {e}")));
    let deadline = Instant::now() + START_LIMIT;
    while Instant::now() < deadline {
        if let Some(key) = running_key(host) {
            show(host, &key);
            exit(0);
        }
        if engine.try_wait().is_ok_and(|status| status.is_some_and(|s| !s.success())) {
            fail(std::fs::read_to_string(&log).unwrap_or_default().trim());
        }
        thread::sleep(Duration::from_millis(100));
    }
    fail(&format!("the engine did not answer. Its messages are in {}", log.display()));
}

/// The port is taken. Leave it to the eyeline that has it, or say that another program does.
pub fn hand_over(host: &str, open_page: bool) -> ! {
    // The other one may have only just started.
    let deadline = Instant::now() + Duration::from_secs(3);
    let key = loop {
        match running_key(host) {
            None if Instant::now() < deadline => thread::sleep(Duration::from_millis(200)),
            found => break found,
        }
    };
    let Some(key) = key else {
        eprintln!("eyeline: another program already uses {host}. Quit it, or start eyeline with another --port.");
        exit(1);
    };
    eprintln!("eyeline: already running at {host} with the options it was started with; leaving it to that one");
    if open_page {
        show(host, &key);
    }
    exit(0);
}

/// The control key, if the program at `host` proves that it holds the same one.
fn running_key(host: &str) -> Option<String> {
    let key = std::fs::read_to_string(key_file(host).ok()?).ok()?;
    let nonce = random_token().ok()?;
    let answer = hello(host, &nonce).ok()?;
    (answer["eyeline"] == proof(&key, host, &nonce)).then_some(key)
}

fn hello(host: &str, nonce: &str) -> io::Result<Value> {
    let deadline = Instant::now() + HELLO_LIMIT;
    let address: SocketAddr = host.parse().map_err(io::Error::other)?;
    let mut stream = TcpStream::connect_timeout(&address, HELLO_LIMIT)?;
    stream.set_read_timeout(Some(HELLO_LIMIT))?;
    stream.write_all(format!("GET /hello?nonce={nonce} HTTP/1.1\r\nHost: {host}\r\n\r\n").as_bytes())?;
    let (mut reply, mut chunk) = (Vec::new(), [0u8; 512]);
    while reply.len() < MAX_HELLO && Instant::now() < deadline {
        match stream.read(&mut chunk)? {
            0 => break,
            n => reply.extend_from_slice(&chunk[..n]),
        }
    }
    let text = String::from_utf8_lossy(&reply);
    let (_, body) = text.split_once("\r\n\r\n").ok_or(io::ErrorKind::InvalidData)?;
    Ok(serde_json::from_str(body)?)
}

/// Open the page in the default browser. The key goes behind the `#`, which browsers never send.
fn show(host: &str, key: &str) {
    if !open(&format!("http://{host}/#{key}")) {
        let file = key_file(host).map_or("~/.eyeline".into(), |path| path.display().to_string());
        fail(&format!("no web browser could be opened. Open http://{host}/# followed by the text in {file}"));
    }
}

/// Not with `/usr/bin/open`: every user of a Mac can read the arguments of a running program, and the key is one.
#[cfg(target_os = "macos")]
fn open(url: &str) -> bool {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    let Some(url) = objc2_foundation::NSURL::URLWithString(&objc2_foundation::NSString::from_str(url)) else {
        return false;
    };
    unsafe {
        let workspace: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
        msg_send![workspace, openURL: &*url]
    }
}

#[cfg(windows)]
use crate::apps::open_page as open;

#[cfg(not(any(target_os = "macos", windows)))]
fn open(url: &str) -> bool {
    let opened =
        Command::new("xdg-open").arg(url).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    opened.is_ok_and(|status| status.success())
}

/// Say what went wrong and stop. A double-clicked app has no terminal, so it also shows an alert.
fn fail(why: &str) -> ! {
    eprintln!("eyeline: {why}");
    if in_app_bundle() {
        let script = "on run argv\ndisplay alert \"Eyeline could not open\" message (item 1 of argv)\nend run";
        let _ = Command::new("/usr/bin/osascript").args(["-e", script, why]).status();
    }
    exit(1);
}

/// Keep the engine alive when this process, its terminal or its app ends.
pub fn outlive_us(command: &mut Command) {
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(command, 0);
    #[cfg(windows)]
    {
        use windows::Win32::System::Threading::{CREATE_NEW_PROCESS_GROUP, DETACHED_PROCESS};
        let alone = DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP;
        std::os::windows::process::CommandExt::creation_flags(command, alone.0);
    }
}

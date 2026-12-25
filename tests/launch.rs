//! Starting eyeline when its port is already taken. Runs the real program with a home directory of
//! its own and no client, so it never records the screen, and `--background`, so no browser opens.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

struct Home(PathBuf);

impl Home {
    fn new(name: &str) -> Home {
        let dir = std::env::temp_dir().join(format!("eyeline-launch-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".eyeline")).unwrap();
        Home(dir)
    }
    fn file(&self, name: &str) -> PathBuf {
        self.0.join(".eyeline").join(name)
    }
    fn token(&self) -> String {
        std::fs::read_to_string(self.file("token")).unwrap_or_default()
    }
    fn key(&self, port: u16) -> String {
        std::fs::read_to_string(self.file(&format!("control-{port}"))).unwrap()
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn eyeline(home: &Path, port: u16) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_eyeline"));
    c.env("HOME", home).env("USERPROFILE", home).args(["--background", "--port", &port.to_string()]);
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    c
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn ask(port: u16, line: &str, key: &str, body: &str) -> std::io::Result<String> {
    let mut s = TcpStream::connect(("127.0.0.1", port))?;
    s.set_read_timeout(Some(Duration::from_secs(5)))?;
    let head = format!("{line} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {key}\r\n");
    s.write_all(format!("{head}Content-Length: {}\r\n\r\n{body}", body.len()).as_bytes())?;
    let mut reply = String::new();
    s.read_to_string(&mut reply)?;
    Ok(reply)
}

fn start(home: &Home) -> (Child, u16) {
    start_as(home, |port| eyeline(&home.0, port))
}

fn start_as(home: &Home, command: impl Fn(u16) -> Command) -> (Child, u16) {
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let child = command(port).spawn().unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !ask(port, "GET /health", &home.token(), "").is_ok_and(|r| r.contains(" 200 ")) {
        assert!(Instant::now() < deadline, "eyeline did not start");
        std::thread::sleep(Duration::from_millis(50));
    }
    (child, port)
}

#[test]
fn a_second_start_leaves_the_work_to_the_first_and_quit_ends_it() {
    let home = Home::new("second");
    let (mut first, port) = start(&home);
    let (key, token) = (home.key(port), home.token());
    assert!(ask(port, "GET /health", "", "").unwrap().contains(" 401 "), "a stranger was answered");

    let second = eyeline(&home.0, port).output().unwrap();
    assert!(second.status.success(), "{}", stderr(&second));
    assert!(stderr(&second).contains("already running") && !stderr(&second).contains(&key));
    assert_eq!((home.key(port), home.token()), (key.clone(), token), "the running one's key still works");

    assert!(ask(port, "POST /control/do", "wrong", r#"{"do":"quit"}"#).unwrap().contains(" 401 "));
    assert!(first.try_wait().unwrap().is_none());
    assert!(ask(port, "POST /control/do", &key, r#"{"do":"quit"}"#).unwrap().contains(" 200 "));
    assert!(first.wait().unwrap().success());
}

#[test]
fn a_second_engine_on_another_port_leaves_the_window_and_the_clients_of_the_first_alone() {
    let home = Home::new("two");
    let (mut first, port) = start(&home);
    let (key, token) = (home.key(port), home.token());
    let (mut second, other) = start(&home);
    assert!(ask(port, "GET /control/state", &home.key(port), "").unwrap().contains(" 200 "));
    assert!(ask(port, "GET /health", &home.token(), "").unwrap().contains(" 200 "));
    assert_eq!((home.key(port), home.token()), (key.clone(), token));
    for (port, engine) in [(port, &mut first), (other, &mut second)] {
        ask(port, "POST /control/do", &home.key(port), r#"{"do":"quit"}"#).unwrap();
        assert!(engine.wait().unwrap().success());
    }
}

#[cfg(unix)]
#[test]
fn kill_and_a_closed_terminal_end_it_in_good_order_but_not_under_nohup() {
    use std::os::unix::process::CommandExt;
    let home = Home::new("kill");
    let start = |on_hangup: libc::sighandler_t| {
        start_as(&home, |port| {
            let mut command = eyeline(&home.0, port);
            let set = move || {
                unsafe { libc::signal(libc::SIGHUP, on_hangup) };
                Ok(())
            };
            unsafe { command.pre_exec(set) };
            command
        })
    };
    let send = |signal: i32, to: &Child| assert_eq!(unsafe { libc::kill(to.id() as i32, signal) }, 0);
    for signal in [libc::SIGTERM, libc::SIGHUP] {
        let (mut engine, _) = start(libc::SIG_DFL);
        send(signal, &engine);
        // It answers the signal itself: a program that a signal ends has no exit code.
        assert_eq!(engine.wait().unwrap().code(), Some(0), "signal {signal}");
    }

    let (mut engine, port) = start(libc::SIG_IGN);
    send(libc::SIGHUP, &engine);
    std::thread::sleep(Duration::from_millis(300));
    assert!(ask(port, "GET /health", &home.token(), "").unwrap().contains(" 200 "));
    send(libc::SIGTERM, &engine);
    assert_eq!(engine.wait().unwrap().code(), Some(0));
}

#[test]
fn a_program_that_only_pretends_to_be_eyeline_gets_no_key_and_a_plain_refusal() {
    let home = Home::new("pretender");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::fs::write(home.file(&format!("control-{port}")), "the-old-key").unwrap();
    let (tx, heard) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            let mut request = [0u8; 2048];
            let n = s.read(&mut request).unwrap_or(0);
            tx.send(String::from_utf8_lossy(&request[..n]).into_owned()).unwrap();
            let body = r#"{"ok":true,"eyeline":"yes"}"#;
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}", body.len());
        }
    });
    let out = eyeline(&home.0, port).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("another program already uses"), "{}", stderr(&out));
    let heard: Vec<String> = heard.try_iter().collect();
    assert!(heard.iter().any(|r| r.starts_with("GET /hello?nonce=")));
    assert!(heard.iter().all(|r| !r.contains("the-old-key")), "{heard:?}");
}

#[cfg(target_os = "macos")]
#[test]
fn the_bar_in_the_app_opens_from_the_command_line_and_from_the_window() {
    let home = Home::new("bar");
    let contents = home.0.join("Eyeline.app/Contents");
    let (program, bar) = (contents.join("MacOS/eyeline"), contents.join("Helpers/Eyeline Bar.app"));
    std::fs::create_dir_all(program.parent().unwrap()).unwrap();
    std::fs::create_dir_all(&bar).unwrap();
    std::fs::copy(env!("CARGO_BIN_EXE_eyeline"), &program).unwrap();
    let (stand_in, calls) = (home.0.join("open"), home.0.join("calls"));
    std::fs::write(&stand_in, format!("#!/bin/sh\nfor a; do echo \"$a\"; done >> '{}'\n", calls.display())).unwrap();
    std::fs::set_permissions(&stand_in, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", home.0.display(), std::env::var("PATH").unwrap());
    let opened = || {
        let args = std::fs::read_to_string(&calls).unwrap();
        std::fs::remove_file(&calls).unwrap();
        assert!(args.trim_end().ends_with("Eyeline.app/Contents/Helpers/Eyeline Bar.app"), "{args}");
        assert_eq!(args.lines().count(), 1, "{args}");
    };

    let out = Command::new(&program).arg("--bar").env("HOME", &home.0).env("PATH", &path).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    opened();
    assert!(!home.file("token").exists(), "it started an engine");

    let (mut engine, port) = start_as(&home, |port| {
        let mut c = eyeline(&home.0, port);
        c.env("EYELINE_BAR", &bar).env("PATH", &path);
        c
    });
    let key = home.key(port);
    assert!(ask(port, "GET /control/state", &key, "").unwrap().contains(r#""bar":true"#));
    assert!(ask(port, "POST /control/do", &home.token(), r#"{"do":"open_bar"}"#).unwrap().contains(" 401 "));
    assert!(!calls.exists());
    assert!(ask(port, "POST /control/do", &key, r#"{"do":"open_bar"}"#).unwrap().contains(" 200 "));
    opened();
    ask(port, "POST /control/do", &key, r#"{"do":"quit"}"#).unwrap();
    assert!(engine.wait().unwrap().success());
}

#[test]
fn without_the_bar_the_reason_is_told_and_the_window_has_no_button_for_it() {
    let home = Home::new("no-bar");
    let out = eyeline(&home.0, 0).arg("--bar").env("EYELINE_BAR", home.0.join("Bar.app")).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("Eyeline's bar"), "{}", stderr(&out));
    let (mut engine, port) = start(&home);
    let key = home.key(port);
    assert!(ask(port, "GET /control/state", &key, "").unwrap().contains(r#""bar":false"#));
    assert!(ask(port, "POST /control/do", &key, r#"{"do":"open_bar"}"#).unwrap().contains("Eyeline's bar"));
    ask(port, "POST /control/do", &key, r#"{"do":"quit"}"#).unwrap();
    assert!(engine.wait().unwrap().success());
}

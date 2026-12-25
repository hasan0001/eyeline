//! One question to the engine and its answer, each over a connection of its own.

use std::io::{self, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

/// A closed door says so at once, but Windows knocks for two seconds more.
const CONNECTING_TAKES: Duration = Duration::from_millis(250);
const MOST_BYTES: u64 = 64 << 20;

pub struct Question {
    pub method: &'static str,
    pub path: String,
    pub headers: Vec<(&'static str, String)>,
    /// In JSON.
    pub body: Option<String>,
    pub limit: Duration,
}

pub struct Answer {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Answer {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(known, _)| known.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
    }

    /// The engine ends the connection after each answer, so what has come is the whole of it, or it broke off.
    fn read(raw: &[u8]) -> Option<Answer> {
        let end = raw.windows(4).position(|part| part == b"\r\n\r\n")?;
        let mut lines = std::str::from_utf8(&raw[..end]).ok()?.split("\r\n");
        let status = lines.next()?.strip_prefix("HTTP/1.")?.split(' ').nth(1)?.parse().ok()?;
        let headers = lines.filter_map(|line| line.split_once(':'));
        let headers = headers.map(|(name, value)| (name.to_string(), value.trim().to_string())).collect();
        let answer = Answer { status, headers, body: raw[end + 4..].to_vec() };
        let is_whole = answer.header("content-length").is_none_or(|length| length.parse() == Ok(answer.body.len()));
        is_whole.then_some(answer)
    }
}

/// An error means that nobody is there, so nothing can have happened yet.
pub fn connect(host: &str, port: u16) -> io::Result<TcpStream> {
    let mut last = io::ErrorKind::NotFound.into();
    for address in (host, port).to_socket_addrs()? {
        match TcpStream::connect_timeout(&address, CONNECTING_TAKES) {
            Ok(stream) => return Ok(stream),
            Err(error) => last = error,
        }
    }
    Err(last)
}

pub fn ask(mut stream: TcpStream, question: &Question) -> io::Result<Answer> {
    let ends = Instant::now() + question.limit;
    let mut head = format!("{} {} HTTP/1.1\r\nHost: {}\r\n", question.method, question.path, stream.peer_addr()?);
    for (name, value) in &question.headers {
        head += &format!("{name}: {value}\r\n");
    }
    let body = question.body.as_deref().unwrap_or_default();
    if question.body.is_some() {
        head += "Content-Type: application/json\r\n";
    }
    head += &format!("Content-Length: {}\r\nConnection: close\r\n\r\n", body.len());
    stream.set_write_timeout(Some(question.limit))?;
    stream.write_all((head + body).as_bytes())?;

    let (mut raw, mut some) = (Vec::new(), vec![0; 64 << 10]);
    loop {
        let left = ends.saturating_duration_since(Instant::now());
        if left.is_zero() || raw.len() as u64 > MOST_BYTES {
            return Err(io::ErrorKind::TimedOut.into());
        }
        stream.set_read_timeout(Some(left))?;
        match stream.read(&mut some) {
            Ok(0) => return Answer::read(&raw).ok_or_else(|| io::ErrorKind::UnexpectedEof.into()),
            Ok(count) => raw.extend_from_slice(&some[..count]),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
}

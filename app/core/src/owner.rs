//! What only the person at the computer may switch, and no AI: whether Eyeline may click and type at all.
//!
//! The engine takes this only from somebody with its control key, which lies in the person's own folder and is never given to
//! an AI. Before the key is sent, the engine has to show that it has the same one.

use crate::computer;
use crate::engine::{Engine, Line, Patience};
use crate::http::{Answer, Question};
use base64::{Engine as _, prelude::BASE64_STANDARD};
use serde_json::{Value, json};
use sha1::{Digest, Sha1};
use std::hash::{BuildHasher, Hasher, RandomState};
use std::path::PathBuf;
use std::time::Duration;

const LIMIT: Duration = Duration::from_secs(3);
/// The handshake of a WebSocket, which the engine uses for its proof, adds this.
const HANDSHAKE: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

/// Every call waits for the engine, so it belongs on a thread of its own.
pub struct Owner {
    engine: Engine,
    key: PathBuf,
}

impl Owner {
    /// None: this person has no home folder.
    pub fn here(engine: Engine) -> Option<Owner> {
        let key = computer::home()?.join(".eyeline").join(format!("control-{}", engine.port()));
        Some(Owner { engine, key })
    }

    pub fn with_key(engine: Engine, key: PathBuf) -> Owner {
        Owner { engine, key }
    }

    /// Whether Eyeline may click and type. None: the engine does not say.
    pub fn may_click(&self) -> Option<bool> {
        let answer = self.ask("GET", "/control/state", None)?;
        let state = serde_json::from_slice::<Value>(&answer.body).ok()?;
        state["input"].as_str().map(|input| input != "disabled")
    }

    /// Switches it, and tells how it is now.
    pub fn let_click(&self, on: bool) -> Option<bool> {
        let order = json!({"do": if on { "allow_input" } else { "forbid_input" }});
        self.ask("POST", "/control/do", Some(order.to_string()))?;
        self.may_click()
    }

    fn ask(&self, method: &'static str, path: &str, body: Option<String>) -> Option<Answer> {
        // The engine writes it when it starts.
        let key = std::fs::read_to_string(&self.key).ok()?;
        let key = key.trim();
        let nonce = format!("{:016x}{:016x}", chance(), chance());
        let hello = self.send("GET", format!("/hello?nonce={nonce}"), None, None)?;
        let shown = serde_json::from_slice::<Value>(&hello.body).ok()?;
        if shown["eyeline"] != proof(key, &self.engine.address(), &nonce) {
            return None;
        }
        self.send(method, path.into(), Some(key), body).filter(|answer| answer.status == 200)
    }

    fn send(&self, method: &'static str, path: String, key: Option<&str>, body: Option<String>) -> Option<Answer> {
        let patience = Patience { lasts: Duration::ZERO, again_after: Duration::ZERO, nobody_there: &|| () };
        let question = Question { method, path, headers: Vec::new(), body, limit: LIMIT };
        self.engine.ask_with(&|| key.map(Into::into), question, patience, &Line::default())
    }
}

/// Nobody can guess it.
fn chance() -> u64 {
    RandomState::new().build_hasher().finish()
}

fn proof(key: &str, host: &str, nonce: &str) -> String {
    BASE64_STANDARD.encode(Sha1::digest(format!("{nonce}|{host}|{key}{HANDSHAKE}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    /// Stands in for the engine, which holds `its_key`. Returns the port and everything it was sent.
    fn engine(its_key: &'static str) -> (u16, Arc<Mutex<Vec<String>>>) {
        let server = TcpListener::bind("127.0.0.1:0").expect("a port");
        let port = server.local_addr().expect("an address").port();
        let heard = Arc::new(Mutex::new(Vec::new()));
        let log = heard.clone();
        std::thread::spawn(move || {
            let mut allowed = false;
            for stream in server.incoming().map_while(Result::ok) {
                let mut reader = BufReader::new(stream.try_clone().expect("a stream"));
                let mut head = String::new();
                while !head.ends_with("\r\n\r\n") && reader.read_line(&mut head).expect("a line") > 0 {}
                let length =
                    head.lines().find_map(|line| line.to_lowercase().strip_prefix("content-length: ")?.parse().ok());
                let mut body = vec![0; length.unwrap_or(0)];
                reader.read_exact(&mut body).expect("a body");
                let body = String::from_utf8(body).expect("text");
                log.lock().expect("a log").push(format!("{head}{body}"));
                let answer = if let Some((_, rest)) = head.split_once("/hello?nonce=") {
                    let nonce = rest.split(' ').next().expect("a nonce");
                    json!({"eyeline": proof(its_key, &format!("127.0.0.1:{port}"), nonce)})
                } else {
                    if body.contains("_input") {
                        allowed = body.contains("allow_input");
                    }
                    json!({"input": if allowed { "agent" } else { "disabled" }})
                };
                let answer = answer.to_string();
                let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", answer.len());
                let _ = (&stream).write_all(format!("{head}{answer}").as_bytes());
            }
        });
        (port, heard)
    }

    fn owner(port: u16, name: &str, key: &str) -> Owner {
        let file = std::env::temp_dir().join(format!("eyeline-key-{name}-{}", std::process::id()));
        std::fs::write(&file, key).expect("a file");
        Owner::with_key(Engine::at("127.0.0.1".into(), port, || Some("token".into())), file)
    }

    #[test]
    fn the_person_can_switch_it_on_and_off() {
        let (port, _) = engine("secret");
        let owner = owner(port, "switch", "secret\n");
        assert_eq!(owner.may_click(), Some(false));
        assert_eq!(owner.let_click(true), Some(true));
        assert_eq!(owner.may_click(), Some(true));
        assert_eq!(owner.let_click(false), Some(false));
        let _ = std::fs::remove_file(&owner.key);
    }

    #[test]
    fn a_stranger_on_the_port_never_gets_the_key() {
        let (port, heard) = engine("another key");
        let owner = owner(port, "stranger", "secret");
        assert_eq!((owner.may_click(), owner.let_click(true)), (None, None));
        let _ = std::fs::remove_file(&owner.key);
        let heard = heard.lock().expect("a log");
        assert!(
            !heard.is_empty() && heard.iter().all(|line| line.starts_with("GET /hello") && !line.contains("secret"))
        );
    }

    #[test]
    fn without_an_engine_nothing_is_known() {
        let owner = Owner::with_key(Engine::at("127.0.0.1".into(), 1, || None), "/nowhere".into());
        assert_eq!(owner.may_click(), None);
    }

    /// The same words as the test of `proof` in the engine's `control.rs` would give.
    #[test]
    fn the_proof_is_the_one_of_a_websocket() {
        // From RFC 6455.
        assert_eq!(
            BASE64_STANDARD.encode(Sha1::digest(format!("dGhlIHNhbXBsZSBub25jZQ=={HANDSHAKE}"))),
            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
        );
    }
}

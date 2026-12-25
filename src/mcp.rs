//! `eyeline mcp`: lets Claude Code, Codex and every other MCP client look at the screen.
//!
//!     claude mcp add --scope user eyeline -- /path/to/eyeline mcp
//!     codex mcp add eyeline -- /path/to/eyeline mcp
//!
//! The AI's program starts this one and writes one JSON message a line. It is a small client of the engine, not
//! the engine: that one is started when a tool is first used, and left running for whoever looks next.

mod engine;
mod script;
mod tools;

use crate::hub::lock;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{self, BufRead, Write};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// 2026-07-28 dropped the initialize handshake: each request names its own version. Clients still open either way,
/// so both are served.
const MODERN: &str = "2026-07-28";
const LEGACY: [&str; 3] = ["2025-11-25", "2025-06-18", "2024-11-05"];
const VERSION: &str = "io.modelcontextprotocol/protocolVersion";
const CAPABILITIES: &str = "io.modelcontextprotocol/clientCapabilities";
const CLIENT: &str = "io.modelcontextprotocol/clientInfo";
const SERVER: &str = "io.modelcontextprotocol/serverInfo";
/// How long a client may keep the list of tools.
const KEEP_MS: u64 = 3_600_000;

/// Serve the client on stdin and stdout until it leaves.
pub fn run() -> ! {
    if tools::is_of_the_eye() {
        thread::spawn(engine::announce);
    }
    let server = Server::default();
    for line in io::stdin().lock().split(b'\n') {
        let Ok(line) = line else { break };
        if !line.trim_ascii().is_empty() {
            server.receive(&line);
        }
    }
    // A tool may still be waiting on the screen. The client is gone, so only a message on its way out is finished.
    let began = Instant::now();
    while server.out.try_lock().is_err() && began.elapsed() < Duration::from_secs(1) {
        thread::sleep(Duration::from_millis(5));
    }
    std::process::exit(0);
}

#[derive(Default)]
struct Server {
    /// Held for one whole message at a time.
    out: Arc<Mutex<()>>,
    /// Calls that still run, by their id as JSON, which tells 1 and "1" apart.
    running: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
    /// From initialize. A modern request names its client itself.
    client: Mutex<String>,
}

/// A request answered with a JSON-RPC error.
struct Refused(Value);

fn refused<T>(code: i32, message: impl Into<String>) -> Result<T, Refused> {
    Err(Refused(json!({"code": code, "message": message.into()})))
}

fn send(out: &Mutex<()>, mut message: Value) {
    message["jsonrpc"] = "2.0".into();
    let line = message.to_string() + "\n";
    let _whole = lock(out);
    let mut stdout = io::stdout().lock();
    // A client that no longer reads has left; stdin ends too, and with it this program.
    let _ = stdout.write_all(line.as_bytes()).and_then(|()| stdout.flush());
}

impl Server {
    fn receive(&self, line: &[u8]) {
        let invalid = |why: &str| send(&self.out, json!({"error": {"code": -32600, "message": why}}));
        let Ok(message) = serde_json::from_slice::<Value>(line) else {
            let error = json!({"code": -32700, "message": "Parse error: that line is not JSON"});
            return send(&self.out, json!({"error": error}));
        };
        let Some(method) = message["method"].as_str() else {
            // A reply needs no answer, but this server never asks anything.
            let reply = message.get("result").or(message.get("error")).is_some() && message.get("method").is_none();
            if !reply {
                invalid("Invalid request");
            }
            return;
        };
        let params = &message["params"];
        let Some(id) = message.get("id") else {
            if method == "notifications/cancelled"
                && let Some(stop) = lock(&self.running).get(&params["requestId"].to_string())
            {
                stop.store(true, SeqCst);
            }
            return;
        };
        if !(id.is_string() || id.is_i64() || id.is_u64()) {
            return invalid("Invalid request: id must be text or a number");
        }
        match self.answer(id, method, params) {
            Ok(Some(result)) => send(&self.out, json!({"id": id, "result": result})),
            Ok(None) => {}
            Err(Refused(error)) => send(&self.out, json!({"id": id, "error": error})),
        }
    }

    /// The result, or `None` when a tool call will send it later.
    fn answer(&self, id: &Value, method: &str, params: &Value) -> Result<Option<Value>, Refused> {
        let meta = &params["_meta"];
        let modern = meta.get(VERSION).is_some() || method == "server/discover";
        if modern {
            if meta.get(VERSION).is_none() || !meta[CAPABILITIES].is_object() {
                return refused(-32602, format!("_meta must carry {VERSION} and {CAPABILITIES}"));
            }
            if meta[VERSION] != MODERN {
                let data = json!({"supported": supported(), "requested": meta[VERSION]});
                return Err(Refused(json!({"code": -32022, "message": "Unsupported protocol version", "data": data})));
            }
        }
        let framed = move |result: Value| if modern { in_modern_form(result) } else { result };
        let kept = |mut result: Value| {
            if modern {
                result["ttlMs"] = KEEP_MS.into();
                result["cacheScope"] = "public".into();
            }
            framed(result)
        };
        let abilities = json!({"tools": {}});
        Ok(Some(match method {
            "server/discover" => kept(json!({
                "supportedVersions": supported(),
                "capabilities": abilities,
                "instructions": tools::instructions(),
            })),
            "tools/list" => kept(json!({"tools": tools::list()})),
            "tools/call" => {
                let Value::Array(tools) = tools::list() else { unreachable!("the tools are a list") };
                let Some(tool) = tools.into_iter().find(|tool| tool["name"] == params["name"]) else {
                    return refused(-32602, format!("Unknown tool: {}", params["name"]));
                };
                let client = if modern { client_name(&meta[CLIENT]) } else { lock(&self.client).clone() };
                let stop = Arc::new(AtomicBool::new(false));
                lock(&self.running).insert(id.to_string(), stop.clone());
                let (out, running) = (self.out.clone(), self.running.clone());
                let (id, given) = (id.clone(), params["arguments"].clone());
                thread::spawn(move || {
                    let result = tools::call(&tool, &given, &client, &stop);
                    lock(&running).remove(&id.to_string());
                    if !stop.load(SeqCst) {
                        send(&out, json!({"id": id, "result": framed(result)}));
                    }
                });
                return Ok(None);
            }
            "ping" => framed(json!({})),
            "initialize" if !modern => {
                *lock(&self.client) = client_name(&params["clientInfo"]);
                let version = LEGACY.into_iter().find(|v| params["protocolVersion"] == *v).unwrap_or(LEGACY[0]);
                json!({
                    "protocolVersion": version, "capabilities": abilities, "serverInfo": about(),
                    "instructions": tools::instructions(),
                })
            }
            _ => return refused(-32601, format!("Method not found: {method}")),
        }))
    }
}

fn supported() -> Vec<&'static str> {
    [&[MODERN], &LEGACY[..]].concat()
}

fn about() -> Value {
    json!({"name": "eyeline", "title": "Eyeline", "version": env!("CARGO_PKG_VERSION")})
}

fn in_modern_form(mut result: Value) -> Value {
    result["resultType"] = "complete".into();
    result["_meta"] = json!({SERVER: about()});
    result
}

/// What the client calls itself, fit for a header line. The engine cleans it again before it shows it.
fn client_name(info: &Value) -> String {
    let allowed = |c: &char| c.is_ascii_alphanumeric() || " ._()/-".contains(*c);
    let name: String = info["name"].as_str().unwrap_or_default().chars().filter(allowed).collect();
    name.trim().chars().take(64).collect()
}

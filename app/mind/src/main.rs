//! `eyeline-mind`: every AI that Eyeline can use, for programs that are not written in Rust.
//!
//!     eyeline-mind list
//!     eyeline-mind models PROVIDER
//!     eyeline-mind run PROVIDER [MODEL] --eyeline PATH --folder PATH --memory PATH
//!
//! `list` and `models` write one JSON array of `parts::Provider` or `parts::Model`. `run` reads `parts::Order` and writes
//! `parts::Thought`, one JSON value a line, until its input ends. Then it ends, and the AI's program with it.

use eye_mind::Setup;
use parts::{Order, Thought};
use serde::Serialize;
use std::env;
use std::io::{self, BufRead, Read, Write};
use std::process::exit;
use std::sync::Arc;

const USAGE: &str = "\
eyeline-mind list
eyeline-mind models PROVIDER
eyeline-mind run PROVIDER [MODEL] --eyeline PATH --folder PATH --memory PATH";

fn main() {
    let words: Vec<String> = env::args().skip(1).collect();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    match words[..] {
        ["list"] => write(&eye_mind::providers()),
        ["models", provider] => write(&eye_mind::models(provider).unwrap_or_else(|| no_such(provider))),
        ["run", provider, ref rest @ ..] => run(provider, rest),
        // Not for people: Antigravity starts it.
        [eye_mind::SHOWS_PICTURE] => {
            let mut about = String::new();
            // Whatever is wrong, the answer has to be one that it understands.
            let _ = io::stdin().read_to_string(&mut about);
            println!("{}", eye_mind::shows_picture(&about));
        }
        _ => wrong("What do you want?"),
    }
}

fn run(provider: &str, words: &[&str]) {
    let (mut model, mut eyeline, mut folder, mut memory) = ("", None, None, None);
    let mut words = words.iter();
    while let Some(word) = words.next() {
        let place = match *word {
            "--eyeline" => &mut eyeline,
            "--folder" => &mut folder,
            "--memory" => &mut memory,
            name if model.is_empty() && !name.starts_with("--") => {
                model = name;
                continue;
            }
            other => wrong(&format!("What is {other}?")),
        };
        // The AI's program works in another folder, where a path from here would lead somewhere else.
        *place = words.next().and_then(|path| std::path::absolute(path).ok());
    }
    let (Some(eyeline), Some(folder), Some(memory)) = (eyeline, folder, memory) else {
        wrong("--eyeline, --folder and --memory are needed.")
    };
    let setup = Setup { model: model.into(), eyeline, folder, memory };
    let tell = Arc::new(|thought: Thought| write(&thought));
    let mut mind = eye_mind::open(provider, setup, tell).unwrap_or_else(|| no_such(provider));
    for line in io::stdin().lock().split(b'\n') {
        let Ok(line) = line else { break };
        if line.trim_ascii().is_empty() {
            continue;
        }
        match serde_json::from_slice::<Order>(&line) {
            Ok(order) => mind.order(order),
            Err(why) => eprintln!("eyeline-mind: this is no order ({why})"),
        }
    }
}

/// One line. When nobody reads any more, the input ends as well, and with it everything.
fn write(value: &impl Serialize) {
    let Ok(mut line) = serde_json::to_vec(value) else { return };
    line.push(b'\n');
    let mut out = io::stdout().lock();
    let _ = out.write_all(&line).and_then(|()| out.flush());
}

fn no_such(provider: &str) -> ! {
    wrong(&format!("There is no provider {provider}."))
}

fn wrong(why: &str) -> ! {
    eprintln!("eyeline-mind: {why}\n\n{USAGE}");
    exit(2);
}

//! Giving a text to whoever pastes next. On X11 the program that copied has to hand it over itself, for as long as nobody
//! copies something else.

use super::{X, is_wayland, open};
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::mpsc::sync_channel;
use std::time::Duration;
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    AtomEnum, ConnectionExt as _, CreateWindowAux, EventMask, PropMode, SELECTION_NOTIFY_EVENT, SelectionNotifyEvent,
    SelectionRequestEvent, WindowClass,
};
use x11rb::wrapper::ConnectionExt as _;

type Any = Box<dyn std::error::Error>;

pub fn put(text: &str) -> Result<(), String> {
    if is_wayland() {
        // Only an app with a window may copy there, and this small one makes itself one.
        let mut copy = Command::new("wl-copy").stdin(Stdio::piped()).spawn().map_err(|e| format!("wl-copy: {e}"))?;
        let given = copy.stdin.take().map(|mut to| to.write_all(text.as_bytes()));
        let _ = copy.wait();
        return given.unwrap_or(Ok(())).map_err(|e| e.to_string());
    }
    let (tell, told) = sync_channel(1);
    let text = text.to_string();
    let serve = move || {
        let owned = own();
        let begun = owned.as_ref().map(|_| ()).map_err(|e| e.to_string());
        let _ = tell.send(begun);
        if let Ok((x, window)) = owned {
            let _ = hand_over(&x, window, &text);
        }
    };
    std::thread::Builder::new().name("clipboard".into()).spawn(serve).map_err(|e| e.to_string())?;
    told.recv_timeout(Duration::from_secs(1)).map_err(|_| "the X server does not answer".to_string())?
}

/// Become the one that others ask for what was copied.
fn own() -> Result<(X, u32), Any> {
    let x = open()?;
    let window = x.to.generate_id()?;
    let (kind, no) = (WindowClass::INPUT_ONLY, CreateWindowAux::new());
    x.to.create_window(0, window, x.root, 0, 0, 1, 1, 0, kind, 0, &no)?.check()?;
    let clipboard = x.atom("CLIPBOARD")?;
    x.to.set_selection_owner(window, clipboard, x11rb::CURRENT_TIME)?.check()?;
    if x.to.get_selection_owner(clipboard)?.reply()?.owner != window {
        return Err("another program keeps the clipboard".into());
    }
    Ok((x, window))
}

fn hand_over(x: &X, _window: u32, text: &str) -> Result<(), Any> {
    loop {
        match x.to.wait_for_event()? {
            Event::SelectionRequest(asked) => answer(x, &asked, text)?,
            // Somebody else has copied something.
            Event::SelectionClear(_) => return Ok(()),
            _ => {}
        }
    }
}

fn answer(x: &X, asked: &SelectionRequestEvent, text: &str) -> Result<(), Any> {
    let (utf8, targets) = (x.atom("UTF8_STRING")?, x.atom("TARGETS")?);
    let string = u32::from(AtomEnum::STRING);
    // Old programs name no place for the answer.
    let into = if asked.property == 0 { asked.target } else { asked.property };
    let mut given = into;
    if asked.target == targets {
        let kinds = [targets, utf8, string];
        x.to.change_property32(PropMode::REPLACE, asked.requestor, into, AtomEnum::ATOM, &kinds)?;
    } else if asked.target == utf8 || asked.target == string {
        x.to.change_property8(PropMode::REPLACE, asked.requestor, into, asked.target, text.as_bytes())?;
    } else {
        given = 0;
    }
    let told = SelectionNotifyEvent {
        response_type: SELECTION_NOTIFY_EVENT,
        sequence: 0,
        time: asked.time,
        requestor: asked.requestor,
        selection: asked.selection,
        target: asked.target,
        property: given,
    };
    x.to.send_event(false, asked.requestor, EventMask::NO_EVENT, told)?;
    x.to.flush()?;
    Ok(())
}

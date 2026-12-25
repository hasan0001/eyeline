//! The questions to the desktop's portal: whether this program may see the screen, and where the pictures come.

use crate::bus::{Bus, Place, next, wait};
use crate::token;
use std::collections::HashMap;
use std::os::fd::OwnedFd;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::time::Duration;
use zbus::message::Type;
use zbus::{MatchRule, MessageStream, ObjectPath, OwnedObjectPath, OwnedVariant, Variant};

const CAST: &str = "org.freedesktop.portal.ScreenCast";
const REQUEST: &str = "org.freedesktop.portal.Request";
const SESSION: &str = "org.freedesktop.portal.Session";
/// How long the portal may take to take note of a question. The person has as long as they like for the answer.
const ANSWERS: Duration = Duration::from_secs(8);
/// Whole displays, and not single windows.
const DISPLAYS: u32 = 1;
/// The pointer is drawn into the pictures.
const WITH_POINTER: u32 = 2;
/// The desktop remembers the answer until the person takes it back.
const FOR_GOOD: u32 = 2;

pub enum No {
    /// The person has said so.
    Refused,
    Failed(String),
}

impl From<zbus::Error> for No {
    fn from(e: zbus::Error) -> No {
        No::Failed(format!("the desktop does not share its screen ({e})"))
    }
}

/// What the desktop shares, until this is dropped.
pub struct Shared {
    bus: Bus,
    session: Place,
}

impl Drop for Shared {
    fn drop(&mut self) {
        let _: Result<(), _> = wait(self.bus.ask(&self.session, SESSION, "Close", &()));
    }
}

type Options<'a> = HashMap<&'a str, Variant<'a>>;

fn portal() -> Place {
    Place { of: "org.freedesktop.portal.Desktop".into(), path: "/org/freedesktop/portal/desktop".into() }
}

/// A name for something of this program that no other question has.
fn name() -> String {
    static LAST: AtomicU32 = AtomicU32::new(0);
    format!("eyeline{}_{}", std::process::id(), LAST.fetch_add(1, Relaxed))
}

/// Ask something that the portal answers later, with a signal. `question` puts it, with these options among others.
async fn answer<'a>(
    bus: &Bus,
    mut options: Options<'a>,
    question: impl AsyncFnOnce(Options<'a>) -> zbus::Result<OwnedObjectPath>,
) -> Result<HashMap<String, OwnedVariant>, No> {
    let handle = name();
    options.insert("handle_token", Variant::from(handle.clone()));
    // Where the answer will come is known beforehand, so that it cannot come before somebody listens.
    let me = bus.name().ok_or_else(|| No::Failed("the session's bus gave this program no name".into()))?;
    let me = me.trim_start_matches(':').replace('.', "_");
    let path = format!("/org/freedesktop/portal/desktop/request/{me}/{handle}");
    let rule = MatchRule::builder().msg_type(Type::Signal).interface(REQUEST).member("Response").path(path).build()?;
    let mut answers = MessageStream::for_match_rule(rule, bus.connection(), None).await?;
    question(options).await?;
    let gone = || No::Failed("the portal went away while it was asked".into());
    let message = next(&mut answers).await.ok_or_else(gone)??;
    let (how, told): (u32, HashMap<String, OwnedVariant>) = message.body().deserialize()?;
    match how {
        0 => Ok(told),
        1 => Err(No::Refused),
        _ => Err(No::Failed("the desktop ended the question".into())),
    }
}

/// Ask for the pictures of a display. The desktop asks its person, unless they have allowed it before.
pub fn ask() -> Result<(Shared, OwnedFd, u32), No> {
    let bus = Bus::session(ANSWERS).map_err(No::Failed)?;
    let kept = token::state_file("screen-permission").ok();
    let permission = kept.as_ref().and_then(|path| token::read_private_file(path));
    // It ends the session when it is dropped, and has to wait for that itself, so it lives outside of this wait.
    let mut shared = None;
    let asked: Result<(OwnedFd, u32), No> = wait(async {
        let portal = portal();
        let version = bus.property::<u32>(&portal, CAST, "version").await?;
        let options = HashMap::from([("session_handle_token", Variant::from(name()))]);
        let made =
            answer(&bus, options, async |options| bus.ask(&portal, CAST, "CreateSession", &(options,)).await).await?;
        let handle = made.get("session_handle").and_then(|handle| String::try_from(handle.clone()).ok());
        let handle = handle.ok_or_else(|| No::Failed("the portal gave no session".into()))?;
        let session = ObjectPath::try_from(handle.clone())?;
        shared = Some(Shared { bus: Bus::same(&bus), session: Place { of: portal.of.clone(), path: handle.clone() } });

        let pointers = bus.property::<u32>(&portal, CAST, "AvailableCursorModes").await.unwrap_or(0);
        let mut options = HashMap::from([("types", Variant::U32(DISPLAYS)), ("multiple", Variant::Bool(false))]);
        if pointers & WITH_POINTER != 0 {
            options.insert("cursor_mode", Variant::U32(WITH_POINTER));
        }
        // Older portals cannot remember.
        if version >= 4 {
            options.insert("persist_mode", Variant::U32(FOR_GOOD));
            if let Some(permission) = &permission {
                options.insert("restore_token", Variant::from(permission.clone()));
            }
        }
        let select = async |options| bus.ask(&portal, CAST, "SelectSources", &(&session, options)).await;
        answer(&bus, options, select).await?;
        let start = async |options| bus.ask(&portal, CAST, "Start", &(&session, "", options)).await;
        let mut started = answer(&bus, HashMap::new(), start).await?;
        // Each permission is good for one time, and the answer has the next one.
        if let (Some(path), Some(Ok(next))) = (&kept, started.remove("restore_token").map(String::try_from)) {
            token::write_private_file(path, &next).unwrap_or_else(|e| crate::trace(|| format!("not remembered: {e}")));
        }
        type Stream = (u32, HashMap<String, OwnedVariant>);
        let streams = started.remove("streams").and_then(|streams| Vec::<Stream>::try_from(streams).ok());
        let (node, _) = streams
            .and_then(|streams| streams.into_iter().next())
            .ok_or_else(|| No::Failed("the desktop shares no screen".into()))?;
        let none = Options::new();
        let fd: zbus::OwnedFd = bus.ask(&portal, CAST, "OpenPipeWireRemote", &(&session, none)).await?;
        Ok((fd.into(), node))
    });
    let (fd, node) = asked?;
    let shared = shared.ok_or_else(|| No::Failed("the portal gave no session".into()))?;
    Ok((shared, fd, node))
}

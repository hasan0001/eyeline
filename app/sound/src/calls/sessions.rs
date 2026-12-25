//! Windows: every program that has a microphone open has a session there. Windows tells when one is new, begins or ends, and
//! when there are other microphones.

use super::{AGAIN, Programs, counts, program_in};
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::{
    AudioSessionDisconnectReason, AudioSessionState, AudioSessionStateActive, AudioSessionStateExpired, DEVICE_STATE,
    DEVICE_STATE_ACTIVE, EDataFlow, ERole, IAudioSessionControl, IAudioSessionControl2, IAudioSessionEvents,
    IAudioSessionEvents_Impl, IAudioSessionManager2, IAudioSessionNotification, IAudioSessionNotification_Impl,
    IMMDevice, IMMDeviceEnumerator, IMMNotificationClient, IMMNotificationClient_Impl, MMDeviceEnumerator, eCapture,
};
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree};
use windows_core::{BOOL, GUID, Interface, PCWSTR, PWSTR, Ref, Result, implement};

#[derive(PartialEq)]
enum Ring {
    /// There may be other microphones.
    Microphones,
    /// A program may have begun or ended to listen.
    Programs,
}

/// Windows rings it from threads of its own, which must not wait and must not ask it anything.
#[implement(IMMNotificationClient, IAudioSessionNotification, IAudioSessionEvents)]
struct Bell(Sender<Ring>);

impl Bell {
    fn ring(&self, ring: Ring) -> Result<()> {
        let _ = self.0.send(ring);
        Ok(())
    }
}

impl IMMNotificationClient_Impl for Bell_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        self.ring(Ring::Microphones)
    }

    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        self.ring(Ring::Microphones)
    }

    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        self.ring(Ring::Microphones)
    }

    fn OnDefaultDeviceChanged(&self, _: EDataFlow, _: ERole, _: &PCWSTR) -> Result<()> {
        Ok(())
    }

    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

impl IAudioSessionNotification_Impl for Bell_Impl {
    fn OnSessionCreated(&self, _: Ref<IAudioSessionControl>) -> Result<()> {
        self.ring(Ring::Programs)
    }
}

impl IAudioSessionEvents_Impl for Bell_Impl {
    fn OnDisplayNameChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> {
        Ok(())
    }

    fn OnIconPathChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> {
        Ok(())
    }

    fn OnSimpleVolumeChanged(&self, _: f32, _: BOOL, _: *const GUID) -> Result<()> {
        Ok(())
    }

    fn OnChannelVolumeChanged(&self, _: u32, _: *const f32, _: u32, _: *const GUID) -> Result<()> {
        Ok(())
    }

    fn OnGroupingParamChanged(&self, _: *const GUID, _: *const GUID) -> Result<()> {
        Ok(())
    }

    fn OnStateChanged(&self, _: AudioSessionState) -> Result<()> {
        self.ring(Ring::Programs)
    }

    fn OnSessionDisconnected(&self, _: AudioSessionDisconnectReason) -> Result<()> {
        self.ring(Ring::Programs)
    }
}

pub struct Sessions {
    rings: Receiver<Ring>,
    bell: IMMNotificationClient,
    devices: Option<IMMDeviceEnumerator>,
    microphones: Vec<Microphone>,
    /// Windows could not be asked the last time.
    is_lost: bool,
    listens: bool,
}

impl Sessions {
    /// It stays with the thread that makes it.
    pub fn new() -> Sessions {
        // SAFETY: this thread is Eyeline's own, and does nothing else with COM. When that fails, so do the questions.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let (rung, rings) = channel();
        // Nothing is known yet.
        let _ = rung.send(Ring::Microphones);
        let bell = Bell(rung).into();
        Sessions { rings, bell, devices: None, microphones: Vec::new(), is_lost: false, listens: false }
    }

    fn look(&mut self, are_new: bool) -> Result<bool> {
        if are_new {
            // The old ones are let go first.
            self.microphones.clear();
            self.microphones = self.all()?;
        }
        // One that has just been pulled out gives no answer.
        let listening = self.microphones.iter_mut().map(|one| one.others_listen().unwrap_or(false));
        Ok(listening.fold(false, |any, one| any | one))
    }

    fn all(&mut self) -> Result<Vec<Microphone>> {
        // SAFETY: COM is ready in this thread, and what it gives is counted and let go by itself.
        unsafe {
            let devices = match &self.devices {
                Some(devices) => devices.clone(),
                None => {
                    let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
                    devices.RegisterEndpointNotificationCallback(&self.bell)?;
                    self.devices.insert(devices).clone()
                }
            };
            let all = devices.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
            let open = |at| Microphone::open(&all.Item(at).ok()?, &self.bell).ok();
            Ok((0..all.GetCount()?).filter_map(open).collect())
        }
    }
}

impl Programs for Sessions {
    fn wait(&mut self, longest: Option<Duration>) -> bool {
        let longest = if self.is_lost { Some(longest.map_or(AGAIN, |longest| longest.min(AGAIN))) } else { longest };
        let first = match longest {
            Some(longest) => self.rings.recv_timeout(longest).ok(),
            None => self.rings.recv().ok(),
        };
        let rings: Vec<Ring> = first.into_iter().chain(self.rings.try_iter()).collect();
        if !rings.is_empty() || self.is_lost {
            let listens = self.look(self.is_lost || rings.contains(&Ring::Microphones));
            self.is_lost = listens.is_err();
            self.listens = listens.unwrap_or(false);
        }
        self.listens
    }
}

struct Microphone {
    manager: IAudioSessionManager2,
    bell: IAudioSessionNotification,
    /// The bell rings when one of these begins or ends to listen.
    sessions: HashMap<String, Session>,
}

impl Microphone {
    fn open(device: &IMMDevice, bell: &IMMNotificationClient) -> Result<Microphone> {
        let bell = bell.cast()?;
        // SAFETY: as in `Sessions::all`.
        unsafe {
            let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
            manager.RegisterSessionNotification(&bell)?;
            Ok(Microphone { manager, bell, sessions: HashMap::new() })
        }
    }

    fn others_listen(&mut self) -> Result<bool> {
        let (mut open, mut listens) = (HashMap::new(), false);
        // SAFETY: as in `Sessions::all`.
        unsafe {
            // Windows tells of new sessions only when somebody has asked for all of them once.
            let all = self.manager.GetSessionEnumerator()?;
            for at in 0..all.GetCount()? {
                let control: IAudioSessionControl2 = all.GetSession(at)?.cast()?;
                let id = text(control.GetSessionInstanceIdentifier()?);
                let session = self.sessions.remove(&id).map_or_else(|| Session::new(&control, &self.bell), Ok)?;
                // Only now, or a change in between would be missed.
                let state = control.GetState()?;
                let is_other = counts(program_in(&id), control.GetProcessId().ok());
                listens |= state == AudioSessionStateActive && is_other;
                if state != AudioSessionStateExpired {
                    open.insert(id, session);
                }
            }
        }
        self.sessions = open;
        Ok(listens)
    }
}

impl Drop for Microphone {
    fn drop(&mut self) {
        // SAFETY: it was registered when this was made.
        let _ = unsafe { self.manager.UnregisterSessionNotification(&self.bell) };
    }
}

struct Session {
    control: IAudioSessionControl2,
    bell: IAudioSessionEvents,
}

impl Session {
    fn new(control: &IAudioSessionControl2, bell: &IAudioSessionNotification) -> Result<Session> {
        let session = Session { control: control.clone(), bell: bell.cast()? };
        // SAFETY: Windows keeps the bell until it is unregistered.
        unsafe { session.control.RegisterAudioSessionNotification(&session.bell)? };
        Ok(session)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: it was registered when this was made. Where that failed, this does nothing.
        let _ = unsafe { self.control.UnregisterAudioSessionNotification(&self.bell) };
    }
}

fn text(given: PWSTR) -> String {
    // SAFETY: Windows gives a text that ends with a zero, and leaves it to whoever has asked to free it.
    unsafe {
        let text = given.to_string().unwrap_or_default();
        CoTaskMemFree(Some(given.as_ptr().cast()));
        text
    }
}

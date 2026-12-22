use super::{Com, device};
use anyhow::Result;
use std::{
    collections::HashSet,
    sync::mpsc::{self, Receiver, Sender},
};
use windows::{
    Win32::{
        Media::Audio::*,
        System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoInitializeEx, CoTaskMemFree},
    },
    core::{Interface, implement},
};

// SAFETY: session notifications and the mute worker run in the same multithreaded COM apartment.
// Transfer only the retained reference; all volume operations run on the mute thread.
struct MtaSession(IAudioSessionControl);
unsafe impl Send for MtaSession {}

#[implement(IAudioSessionNotification)]
struct SessionListener {
    sender: Sender<MtaSession>,
}

impl IAudioSessionNotification_Impl for SessionListener_Impl {
    fn OnSessionCreated(
        &self,
        session: Option<&IAudioSessionControl>,
    ) -> windows::core::Result<()> {
        if let Some(session) = session {
            // Never wait, change volume, or unregister callbacks on the session-manager thread.
            let _ = self.sender.send(MtaSession(session.clone()));
        }
        Ok(())
    }
}

pub(super) struct Mute {
    manager: IAudioSessionManager2,
    listener: IAudioSessionNotification,
    incoming: Receiver<MtaSession>,
    changed: Vec<ISimpleAudioVolume>,
    seen: HashSet<String>,
    registered: bool,
    own_process: u32,
    _com: Com,
}

impl Mute {
    fn apply(&mut self, control: &IAudioSessionControl) -> Result<()> {
        let session: IAudioSessionControl2 = control.cast()?;
        if unsafe { session.GetProcessId()? } == self.own_process {
            return Ok(());
        }
        let id = unsafe { session.GetSessionInstanceIdentifier()? };
        let key = unsafe { id.to_string() };
        unsafe { CoTaskMemFree(Some(id.0.cast())) };
        let key = key?;
        if self.seen.contains(&key) {
            return Ok(());
        }
        let volume: ISimpleAudioVolume = control.cast()?;
        // Already-muted sessions are left alone and must never be unmuted on exit.
        if !unsafe { volume.GetMute()?.as_bool() } {
            unsafe { volume.SetMute(true, std::ptr::null())? };
            self.changed.push(volume);
        }
        self.seen.insert(key);
        Ok(())
    }

    pub(super) fn apply_new_sessions(&mut self) {
        while let Ok(session) = self.incoming.try_recv() {
            if let Err(error) = self.apply(&session.0) {
                crate::logging::error(&format!("Mute audio session: {error:#}"));
            }
        }
    }
}

impl Drop for Mute {
    fn drop(&mut self) {
        if self.registered {
            let _ = unsafe { self.manager.UnregisterSessionNotification(&self.listener) };
        }
        for volume in &self.changed {
            if let Err(error) = unsafe { volume.SetMute(false, std::ptr::null()) } {
                crate::logging::error(&format!("Restore audio session: {error}"));
            }
        }
    }
}

pub(super) fn while_recording<T>(enabled: bool, record: impl FnOnce() -> T) -> T {
    if !enabled {
        return record();
    }
    std::thread::scope(|scope| {
        let (done, stop) = mpsc::channel::<()>();
        scope.spawn(move || {
            let mut mute = match start(true) {
                Ok(Some(mute)) => mute,
                Ok(None) => return,
                Err(error) => {
                    crate::logging::error(&format!("Mute other apps: {error:#}"));
                    return;
                }
            };
            while let Err(mpsc::RecvTimeoutError::Timeout) =
                stop.recv_timeout(std::time::Duration::from_millis(10))
            {
                mute.apply_new_sessions();
            }
        });
        let result = record();
        drop(done);
        result
    })
}

pub(super) fn start(enabled: bool) -> Result<Option<Mute>> {
    if !enabled {
        return Ok(None);
    }
    // Keep MTA initialized until the callback and all session references are released.
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
    let com = Com;
    let manager: IAudioSessionManager2 = unsafe { device(false, "")?.Activate(CLSCTX_ALL, None)? };
    let (sender, incoming) = mpsc::channel();
    let listener: IAudioSessionNotification = SessionListener { sender }.into();
    let mut mute = Mute {
        manager,
        listener,
        incoming,
        changed: Vec::new(),
        seen: HashSet::new(),
        registered: false,
        own_process: std::process::id(),
        _com: com,
    };
    unsafe { mute.manager.RegisterSessionNotification(&mute.listener)? };
    mute.registered = true;
    let sessions = unsafe { mute.manager.GetSessionEnumerator()? };
    // GetCount enables notifications. Register first so new sessions cannot be lost
    // between the initial snapshot and the recording loop.
    let count = unsafe { sessions.GetCount()? };
    for index in 0..count {
        if let Err(error) = unsafe { sessions.GetSession(index) }
            .map_err(anyhow::Error::from)
            .and_then(|session| mute.apply(&session))
        {
            crate::logging::error(&format!("Mute audio session: {error:#}"));
        }
    }
    mute.apply_new_sessions();
    Ok(Some(mute))
}
#[cfg(test)]
mod tests;

use super::*;
use std::os::windows::process::CommandExt;
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::System::Com::CoCreateGuid;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

fn silent_session() -> (IAudioClient, ISimpleAudioVolume) {
    let endpoint = device(false, "").unwrap();
    let client: IAudioClient = unsafe { endpoint.Activate(CLSCTX_ALL, None).unwrap() };
    let format = WAVEFORMATEX {
        wFormatTag: 1,
        nChannels: 1,
        nSamplesPerSec: super::super::RATE as u32,
        nAvgBytesPerSec: (super::super::RATE * 2) as u32,
        nBlockAlign: 2,
        wBitsPerSample: 16,
        cbSize: 0,
    };
    unsafe {
        let guid = CoCreateGuid().unwrap();
        client
            .Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_NOPERSIST,
                1_000_000,
                0,
                &format,
                Some(&guid),
            )
            .unwrap();
        let render: IAudioRenderClient = client.GetService().unwrap();
        let frames = client.GetBufferSize().unwrap();
        let _ = render.GetBuffer(frames).unwrap();
        render
            .ReleaseBuffer(frames, AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)
            .unwrap();
        client.Start().unwrap();
        let volume = client.GetService::<ISimpleAudioVolume>().unwrap();
        (client, volume)
    }
}

fn wait_file(path: &Path) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !path.is_file() {
        assert!(
            Instant::now() < deadline,
            "Audio helper timed out: {}",
            path.display()
        );
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
#[ignore = "Subprocess helper for the native audio-session mute test"]
fn session_helper_process() {
    let root = PathBuf::from(std::env::var_os("WISPR_BROKE_MUTE_TEST_DIR").unwrap());
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap() };
    let _com = Com;
    let first = silent_session();
    let second = silent_session();
    unsafe { second.1.SetMute(true, std::ptr::null()).unwrap() };
    fs::write(root.join("ready"), b"ready").unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut late = None;
    while !root.join("stop").is_file() {
        assert!(Instant::now() < deadline, "Audio helper was not stopped");
        if late.is_none() && root.join("create-late").is_file() {
            late = Some(silent_session());
            fs::write(root.join("late-ready"), b"ready").unwrap();
        }
        thread::sleep(Duration::from_millis(10));
    }
    unsafe {
        first.0.Stop().unwrap();
        second.0.Stop().unwrap();
        if let Some(late) = late {
            late.0.Stop().unwrap();
        }
    }
}

struct Helper {
    child: Child,
    root: PathBuf,
}
impl Drop for Helper {
    fn drop(&mut self) {
        let _ = fs::write(self.root.join("stop"), b"stop");
        let deadline = Instant::now() + Duration::from_secs(3);
        while matches!(self.child.try_wait(), Ok(None)) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn process_volumes(manager: &IAudioSessionManager2, process: u32) -> Vec<ISimpleAudioVolume> {
    unsafe {
        let sessions = manager.GetSessionEnumerator().unwrap();
        (0..sessions.GetCount().unwrap())
            .filter_map(|index| {
                let control = sessions.GetSession(index).ok()?;
                let session: IAudioSessionControl2 = control.cast().ok()?;
                (session.GetProcessId().ok()? == process).then(|| control.cast().unwrap())
            })
            .collect()
    }
}

#[test]
#[ignore = "Uses the configured output and briefly mutes other apps; no microphone capture"]
fn local_recording_mute_preserves_feedback_and_restores_sessions() {
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap() };
    let _com = Com;
    let endpoint = device(false, "").unwrap();
    let master: IAudioEndpointVolume = unsafe { endpoint.Activate(CLSCTX_ALL, None).unwrap() };
    let original_mute = unsafe { master.GetMute().unwrap() };
    let original_level = unsafe { master.GetMasterVolumeLevelScalar().unwrap() };
    let own = silent_session();
    assert!(!unsafe { own.1.GetMute().unwrap().as_bool() });
    let root = std::env::temp_dir().join(format!(
        "wispr-broke-mute-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&root).unwrap();
    let child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "audio::muting::tests::session_helper_process",
            "--ignored",
            "--nocapture",
        ])
        .creation_flags(CREATE_NO_WINDOW.0)
        .env("WISPR_BROKE_MUTE_TEST_DIR", &root)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let helper = Helper { child, root };
    wait_file(&helper.root.join("ready"));
    let manager: IAudioSessionManager2 = unsafe { endpoint.Activate(CLSCTX_ALL, None).unwrap() };
    let before = process_volumes(&manager, helper.child.id());
    assert_eq!(before.len(), 2);
    let initial: Vec<_> = before
        .iter()
        .map(|volume| unsafe { volume.GetMute().unwrap().as_bool() })
        .collect();
    assert_eq!(initial.iter().filter(|muted| **muted).count(), 1);
    let mut mute = start(true).unwrap().unwrap();
    assert!(
        before
            .iter()
            .all(|volume| unsafe { volume.GetMute().unwrap().as_bool() })
    );
    assert!(!unsafe { own.1.GetMute().unwrap().as_bool() });
    assert_eq!(unsafe { master.GetMute().unwrap() }, original_mute);
    fs::write(helper.root.join("create-late"), b"create").unwrap();
    wait_file(&helper.root.join("late-ready"));
    let deadline = Instant::now() + Duration::from_secs(3);
    let after = loop {
        mute.apply_new_sessions();
        let sessions = process_volumes(&manager, helper.child.id());
        if sessions.len() == 3
            && sessions
                .iter()
                .all(|volume| unsafe { volume.GetMute().unwrap().as_bool() })
        {
            break sessions;
        }
        assert!(Instant::now() < deadline, "New audio session was not muted");
        thread::sleep(Duration::from_millis(10));
    };
    let preferences = crate::settings::Settings::load().unwrap().preferences;
    super::super::play_feedback(&preferences.output_device, preferences.volume, false, None)
        .unwrap();
    mute.apply_new_sessions();
    assert!(!unsafe { own.1.GetMute().unwrap().as_bool() });
    drop(mute);
    for (volume, was_muted) in before.iter().zip(initial) {
        assert_eq!(unsafe { volume.GetMute().unwrap().as_bool() }, was_muted);
    }
    assert_eq!(
        after
            .iter()
            .filter(|volume| unsafe { volume.GetMute().unwrap().as_bool() })
            .count(),
        1
    );
    assert_eq!(unsafe { master.GetMute().unwrap() }, original_mute);
    assert_eq!(
        unsafe { master.GetMasterVolumeLevelScalar().unwrap() },
        original_level
    );
    super::super::play_feedback(&preferences.output_device, preferences.volume, true, None)
        .unwrap();
    unsafe { own.0.Stop().unwrap() };
    println!(
        "Other sessions muted, new sessions caught, feedback exempt, and original mute states restored; endpoint untouched."
    );
}

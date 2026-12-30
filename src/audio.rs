mod muting;
mod silence;
mod spectrum;

use crate::preferences::Preferences;
use anyhow::{Context, Result, ensure};
use std::{slice, sync::mpsc::Sender, time::Instant};
use windows::{
    Win32::{
        Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
        Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT},
        Media::Audio::*,
        System::{
            Com::{
                CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
                CoUninitialize, STGM_READ,
            },
            Threading::{CreateEventW, SetEvent, WaitForMultipleObjects, WaitForSingleObject},
        },
    },
    core::{BSTR, GUID, PCWSTR},
};

pub const RATE: usize = 16_000;
pub const CHUNK: usize = RATE / 50; // Deliver 20 ms frames aligned with the encoder.
pub const SPECTRUM_BANDS: usize = 12;
pub type Spectrum = [f32; SPECTRUM_BANDS];
const LIMIT: usize = RATE * 120;

pub type AudioPacket = Result<Vec<f32>>;

// Events are kernel objects safe to signal from either of the two owning threads.
pub struct Event(usize);

impl Event {
    pub fn new() -> Result<Self> {
        let handle = unsafe { CreateEventW(None, false, false, PCWSTR::null())? };
        Ok(Self(handle.0 as usize))
    }

    pub fn signal(&self) {
        let _ = unsafe { SetEvent(self.handle()) };
    }

    fn handle(&self) -> HANDLE {
        HANDLE(self.0 as *mut _)
    }
}

impl Drop for Event {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.handle()) };
    }
}

struct Com;
impl Drop for Com {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub id: String,
    pub name: String,
    pub channels: u16,
    pub is_default: bool,
}

pub fn devices(input: bool) -> Result<Vec<Device>> {
    std::thread::spawn(move || -> Result<Vec<Device>> {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
        let _com = Com;
        let enumerator: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };
        let collection = unsafe {
            enumerator
                .EnumAudioEndpoints(if input { eCapture } else { eRender }, DEVICE_STATE_ACTIVE)?
        };
        let default_id = unsafe {
            enumerator.GetDefaultAudioEndpoint(if input { eCapture } else { eRender }, eConsole)
        }
        .ok()
        .and_then(|device| unsafe { device.GetId() }.ok())
        .map(|id| {
            let name = unsafe { id.to_string() }.unwrap_or_default();
            unsafe { CoTaskMemFree(Some(id.0.cast())) };
            name
        });
        let mut devices = Vec::new();
        for index in 0..unsafe { collection.GetCount()? } {
            let device = unsafe { collection.Item(index)? };
            let id = unsafe { device.GetId()? };
            let name = unsafe {
                let store = device.OpenPropertyStore(STGM_READ)?;
                BSTR::try_from(&store.GetValue(&PKEY_Device_FriendlyName)?)?.to_string()
            };
            let id_string = unsafe { id.to_string()? };
            unsafe { CoTaskMemFree(Some(id.0.cast())) };
            let channels = device_channels(&device).unwrap_or(1);
            devices.push(Device {
                is_default: default_id.as_ref() == Some(&id_string),
                id: id_string,
                name,
                channels,
            });
        }
        Ok(devices)
    })
    .join()
    .map_err(|_| anyhow::anyhow!("Could not list audio devices."))?
}

fn device(input: bool, id: &str) -> Result<IMMDevice> {
    let enumerator: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };
    unsafe {
        if id.is_empty() {
            Ok(enumerator
                .GetDefaultAudioEndpoint(if input { eCapture } else { eRender }, eConsole)?)
        } else {
            let id: Vec<_> = id.encode_utf16().chain([0]).collect();
            Ok(enumerator.GetDevice(PCWSTR(id.as_ptr()))?)
        }
    }
}

fn device_channels(device: &IMMDevice) -> Result<u16> {
    let client: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None)? };
    mix_channels(&client)
}

fn mix_channels(client: &IAudioClient) -> Result<u16> {
    unsafe {
        let format = client.GetMixFormat()?;
        let channels = (*format).nChannels;
        CoTaskMemFree(Some(format.cast()));
        Ok(channels.clamp(1, 64))
    }
}

// 16-bit PCM at RATE. WASAPI rejects a plain WAVEFORMATEX with more than two channels
// (E_INVALIDARG), so microphone arrays need the extensible layout. A zero channel mask
// means the channels have no speaker positions, as microphone arrays report themselves.
fn capture_format(channels: u16) -> WAVEFORMATEXTENSIBLE {
    let extensible = channels > 2;
    WAVEFORMATEXTENSIBLE {
        Format: WAVEFORMATEX {
            wFormatTag: if extensible { 0xFFFE } else { 1 }, // WAVE_FORMAT_EXTENSIBLE or _PCM
            nChannels: channels,
            nSamplesPerSec: RATE as u32,
            nAvgBytesPerSec: (RATE * 2 * channels as usize) as u32,
            nBlockAlign: 2 * channels,
            wBitsPerSample: 16,
            cbSize: if extensible { 22 } else { 0 },
        },
        Samples: WAVEFORMATEXTENSIBLE_0 {
            wValidBitsPerSample: 16,
        },
        dwChannelMask: 0,
        // KSDATAFORMAT_SUBTYPE_PCM
        SubFormat: GUID::from_u128(0x00000001_0000_0010_8000_00aa00389b71),
    }
}

// Prepare playback concurrently with microphone setup. The capture thread
// only signals readiness. Dropping both senders on startup failure stays silent.
fn cue_sequence(
    play: impl Fn(Option<&std::sync::mpsc::Receiver<()>>) + Send + 'static,
) -> (Sender<()>, Sender<()>) {
    let (start, ready) = std::sync::mpsc::channel();
    let (end, finished) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        play(Some(&ready));
        if finished.recv().is_ok() {
            play(None);
        }
    });
    (start, end)
}

// Port of Bean Desktop's default Soft cue in dictation-notch-ui.js (playCue).
fn feedback_samples(ending: bool, volume: u32) -> Vec<i16> {
    let notes = if ending {
        [659.25, 523.25]
    } else {
        [523.25, 659.25]
    };
    let peak = volume.min(100) as f32 / 100.0 * 0.16;
    (0..RATE * 210 / 1000)
        .map(|index| {
            if peak == 0.0 {
                return 0;
            }
            let time = index as f32 / RATE as f32;
            let sample = notes
                .iter()
                .enumerate()
                .map(|(note, frequency)| {
                    let local = time - note as f32 * 0.07;
                    if !(0.0..0.14).contains(&local) {
                        return 0.0;
                    }
                    let gain = if local < 0.008 {
                        peak * local / 0.008
                    } else if local < 0.12 {
                        peak * (0.0001 / peak).powf((local - 0.008) / 0.112)
                    } else {
                        0.0001
                    };
                    (local * frequency * std::f32::consts::TAU).sin() * gain
                })
                .sum::<f32>();
            (sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i16
        })
        .collect()
}

fn play_feedback(
    device_id: &str,
    volume: u32,
    ending: bool,
    ready: Option<&std::sync::mpsc::Receiver<()>>,
) -> Result<()> {
    let samples = feedback_samples(ending, volume);
    let frames = samples.len() as u32;
    let duration = (frames as u64 * 1_000_000).div_ceil(RATE as u64);
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
    let _com = Com;
    let endpoint = device(false, device_id)?;
    let client: IAudioClient = unsafe { endpoint.Activate(CLSCTX_ALL, None)? };
    let format = WAVEFORMATEX {
        wFormatTag: 1,
        nChannels: 1,
        nSamplesPerSec: RATE as u32,
        nAvgBytesPerSec: (RATE * 2) as u32,
        nBlockAlign: 2,
        wBitsPerSample: 16,
        cbSize: 0,
    };
    unsafe {
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
            ((duration + 10_000) * 10) as i64,
            0,
            &format,
            None,
        )?;
        let render: IAudioRenderClient = client.GetService()?;
        ensure!(
            client.GetBufferSize()? >= frames,
            "Audio feedback buffer is too small."
        );
        let buffer = render.GetBuffer(frames)?.cast::<i16>();
        std::ptr::copy_nonoverlapping(samples.as_ptr(), buffer, samples.len());
        render.ReleaseBuffer(frames, 0)?;
        if ready.is_some_and(|signal| signal.recv().is_err()) {
            return Ok(());
        }
        client.Start()?;
        std::thread::sleep(std::time::Duration::from_micros(duration + 20_000));
        client.Stop()?;
    }
    Ok(())
}

// Keep dictionaries, snippets and model settings off the mic startup path.
pub struct CaptureOptions {
    microphone: String,
    input_channel: usize,
    mute_while_recording: bool,
    feedback: Option<(String, u32)>,
}

impl From<&Preferences> for CaptureOptions {
    fn from(p: &Preferences) -> Self {
        Self {
            microphone: p.microphone.clone(),
            input_channel: p.input_channel,
            mute_while_recording: p.mute_while_recording,
            feedback: (p.audio_feedback && p.volume > 0)
                .then(|| (p.output_device.clone(), p.volume)),
        }
    }
}

pub fn capture(
    stop: &Event,
    output: Sender<AudioPacket>,
    preferences: CaptureOptions,
    mut on_spectrum: impl FnMut(Spectrum),
    on_finish: impl FnOnce(),
) -> Result<()> {
    let cues = preferences.feedback.map(|(output_id, volume)| {
        cue_sequence(move |ready| {
            if let Err(error) = play_feedback(&output_id, volume, ready.is_none(), ready) {
                crate::logging::error(&format!("Audio feedback: {error:#}"));
            }
        })
    });
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
    let _com = Com;
    let microphone =
        device(true, &preferences.microphone).context("The selected microphone is unavailable.")?;
    let client = unsafe { microphone.Activate::<IAudioClient>(CLSCTX_ALL, None)? };
    let channels = mix_channels(&client)?;
    ensure!(
        preferences.input_channel <= channels as usize,
        "The selected input channel is unavailable on this microphone."
    );
    let format = capture_format(channels);
    let ready = Event::new()?;
    let capture = unsafe {
        client
            .Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
                0,
                0,
                (&raw const format).cast(),
                None,
            )
            .context(
                "Could not initialize the Windows microphone. Check microphone access in Settings.",
            )?;
        client.SetEventHandle(ready.handle())?;
        client.GetService::<IAudioCaptureClient>()?
    };
    if unsafe { WaitForSingleObject(stop.handle(), 0) } == WAIT_OBJECT_0 {
        return Ok(());
    }
    // Start WASAPI first. Neither cue playback nor Windows session enumeration
    // may block the capture thread while the opening words arrive.
    unsafe { client.Start()? };
    if let Some((start, _)) = &cues {
        let _ = start.send(());
    }
    let result = muting::while_recording(preferences.mute_while_recording, || {
        let result = record_packets(
            &capture,
            stop,
            &ready,
            &output,
            &mut on_spectrum,
            (channels as usize, preferences.input_channel),
        );
        // Final recognition can start while Windows restores the audio sessions.
        drop(output);
        let stopped = unsafe { client.Stop() };
        result.and(stopped.map_err(Into::into))
    });
    if let Some((_, end)) = cues {
        let _ = end.send(());
    }
    on_finish();
    result
}

fn record_packets(
    capture: &IAudioCaptureClient,
    stop: &Event,
    ready: &Event,
    output: &Sender<AudioPacket>,
    on_spectrum: &mut impl FnMut(Spectrum),
    (channels, channel): (usize, usize),
) -> Result<()> {
    let mut pending = Vec::with_capacity(CHUNK);
    let mut total = 0;
    let mut spectrum = spectrum::Analyzer::default();
    let mut silence = silence::SilenceTimeout::default();
    let started = Instant::now();
    loop {
        let wait =
            unsafe { WaitForMultipleObjects(&[stop.handle(), ready.handle()], false, 2_000) };
        ensure!(
            wait != WAIT_TIMEOUT,
            "The microphone stopped delivering audio."
        );
        ensure!(
            wait == WAIT_OBJECT_0 || wait.0 == WAIT_OBJECT_0.0 + 1,
            "Microphone wait failed."
        );
        let stopping = wait == WAIT_OBJECT_0;
        while total < LIMIT && unsafe { capture.GetNextPacketSize()? } != 0 {
            let mut data = std::ptr::null_mut();
            let mut count = 0;
            let mut flags = 0;
            unsafe { capture.GetBuffer(&mut data, &mut count, &mut flags, None, None)? };
            let available = (count as usize).min(LIMIT - total);
            let packet_start = pending.len();
            if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                pending.resize(pending.len() + available, 0.0);
            } else {
                // WASAPI owns the PCM until ReleaseBuffer. Copy and normalize while it is valid.
                let pcm = unsafe { slice::from_raw_parts(data, available * 2 * channels) };
                pending.extend(pcm.chunks_exact(channels * 2).map(|frame| {
                    if channel == 0 {
                        frame
                            .as_chunks::<2>()
                            .0
                            .iter()
                            .map(|sample| f32::from(i16::from_le_bytes([sample[0], sample[1]])))
                            .sum::<f32>()
                            / (32768.0 * channels as f32)
                    } else {
                        let index = (channel - 1) * 2;
                        f32::from(i16::from_le_bytes([frame[index], frame[index + 1]])) / 32768.0
                    }
                }));
            }
            unsafe { capture.ReleaseBuffer(count)? };
            let silence_expired = silence.observe(&pending[packet_start..]);
            total += available;
            spectrum.push(&pending[packet_start..], on_spectrum);
            while pending.len() >= CHUNK {
                let chunk: Vec<_> = pending.drain(..CHUNK).collect();
                if output.send(Ok(chunk)).is_err() {
                    return Ok(());
                }
            }
            if silence_expired {
                if !pending.is_empty() {
                    let _ = output.send(Ok(pending));
                }
                return Ok(());
            }
        }
        if stopping || total >= LIMIT || started.elapsed().as_secs() >= 120 {
            if !pending.is_empty() {
                let _ = output.send(Ok(pending));
            }
            return Ok(());
        }
    }
}

// Meeting capture does not mute other programs, play cues or end on silence.
// Both endpoints are drained on the same COM thread and clocked by the recorder.
pub struct MeetingInput {
    capture: IAudioCaptureClient,
    client: IAudioClient,
    channels: usize,
    channel: usize,
    _com: Com,
}
impl MeetingInput {
    pub fn open(mic: bool, id: &str, channel: usize) -> Result<Self> {
        let input = Self::initialize(mic, id, channel)?;
        unsafe { input.client.Start()? };
        Ok(input)
    }
    fn initialize(mic: bool, id: &str, channel: usize) -> Result<Self> {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
        let com = Com;
        let endpoint = device(mic, id)?;
        let client = unsafe { endpoint.Activate::<IAudioClient>(CLSCTX_ALL, None)? };
        let channels = mix_channels(&client)?;
        ensure!(
            channel <= channels as usize,
            "Select an available microphone channel."
        );
        let format = capture_format(channels);
        let flags =
            AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | if mic { 0 } else { AUDCLNT_STREAMFLAGS_LOOPBACK };
        unsafe {
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                flags,
                2_000_000,
                0,
                (&raw const format).cast(),
                None,
            )?;
            let capture = client.GetService::<IAudioCaptureClient>()?;
            Ok(Self {
                client,
                capture,
                channels: channels as usize,
                channel,
                _com: com,
            })
        }
    }
    pub fn drain(&self, pcm: &mut Vec<i16>) -> Result<()> {
        unsafe {
            while self.capture.GetNextPacketSize()? != 0 {
                let mut data = std::ptr::null_mut();
                let (mut count, mut flags) = (0, 0);
                self.capture
                    .GetBuffer(&mut data, &mut count, &mut flags, None, None)?;
                if data.is_null() || flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
                    pcm.resize(pcm.len() + count as usize, 0);
                } else {
                    // Copy before returning the packet to WASAPI. Never retain a device pointer.
                    for frame in slice::from_raw_parts(data, count as usize * 2 * self.channels)
                        .chunks_exact(2 * self.channels)
                    {
                        let at = |i: usize| i16::from_le_bytes([frame[2 * i], frame[2 * i + 1]]);
                        pcm.push(if self.channel > 0 {
                            at(self.channel - 1)
                        } else {
                            ((0..self.channels).map(|i| i32::from(at(i))).sum::<i32>()
                                / self.channels as i32) as i16
                        });
                    }
                }
                self.capture.ReleaseBuffer(count)?;
            }
        }
        Ok(())
    }
}
impl Drop for MeetingInput {
    fn drop(&mut self) {
        let _ = unsafe { self.client.Stop() };
    }
}
#[cfg(test)]
mod feedback_tests {
    use super::*;

    #[test]
    #[ignore = "Requires Windows speakers and microphone devices. Neither stream is started."]
    fn meeting_endpoints_accept_simultaneous_pcm_formats() -> Result<()> {
        let _output = MeetingInput::initialize(false, "", 0)?;
        let _microphone = MeetingInput::initialize(true, "", 0)?;
        Ok(())
    }

    #[test]
    fn microphone_arrays_use_the_extensible_format() {
        for (channels, tag, extra) in [(1, 1, 0), (2, 1, 0), (4, 0xFFFE, 22)] {
            // Copy the packed fields before comparing them.
            let format = capture_format(channels).Format;
            let (actual_tag, actual_extra) = (format.wFormatTag, format.cbSize);
            let (actual_channels, align) = (format.nChannels, format.nBlockAlign);
            assert_eq!((actual_tag, actual_extra), (tag, extra));
            assert_eq!((actual_channels, align), (channels, 2 * channels));
        }
    }

    fn energy(samples: &[i16], start: f64, end: f64, frequency: f64) -> f64 {
        let from = (start * RATE as f64) as usize;
        let to = (end * RATE as f64) as usize;
        let (sine, cosine) =
            samples[from..to]
                .iter()
                .enumerate()
                .fold((0.0, 0.0), |(s, c), (index, &sample)| {
                    let phase = std::f64::consts::TAU * frequency * index as f64 / RATE as f64;
                    (
                        s + sample as f64 * phase.sin(),
                        c + sample as f64 * phase.cos(),
                    )
                });
        sine.hypot(cosine)
    }

    #[test]
    fn failed_capture_drops_prepared_audio_without_playing_either_cue() {
        let (tx, rx) = std::sync::mpsc::channel();
        let signals = cue_sequence(move |ready| {
            let playing = ready.is_none_or(|signal| signal.recv().is_ok());
            tx.send(playing).unwrap();
        });
        drop(signals);
        assert!(!rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap());
        assert_eq!(
            rx.recv_timeout(std::time::Duration::from_secs(2)),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected)
        );
    }

    #[test]
    fn capture_can_finish_while_start_cue_is_still_playing() {
        use std::{sync::mpsc, time::Duration};
        let (events, heard) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let (start, end) = cue_sequence(move |ready| {
            if let Some(signal) = ready {
                signal.recv().unwrap();
            }
            let ending = ready.is_none();
            events.send(ending).unwrap();
            if !ending {
                wait.recv_timeout(Duration::from_secs(2)).unwrap();
            }
        });
        start.send(()).unwrap();
        assert!(!heard.recv_timeout(Duration::from_secs(2)).unwrap());
        end.send(()).unwrap();
        assert!(heard.try_recv().is_err());
        release.send(()).unwrap();
        assert!(heard.recv_timeout(Duration::from_secs(2)).unwrap());
    }

    #[test]
    fn bean_soft_cues_have_both_original_notes_in_start_and_stop_order() {
        for ending in [false, true] {
            let samples = feedback_samples(ending, 100);
            assert_eq!(samples.len(), RATE * 210 / 1000);
            assert_eq!(samples[0], 0);
            assert!(samples.iter().all(|sample| sample.unsigned_abs() < 12_000));
            let (first, second) = if ending {
                (659.25, 523.25)
            } else {
                (523.25, 659.25)
            };
            assert!(
                energy(&samples, 0.008, 0.065, first)
                    > energy(&samples, 0.008, 0.065, second) * 3.0
            );
            assert!(
                energy(&samples, 0.145, 0.19, second) > energy(&samples, 0.145, 0.19, first) * 3.0
            );
        }
    }

    #[test]
    fn feedback_volume_mutes_scales_attack_and_clamps_to_full_volume() {
        assert!(feedback_samples(false, 0).iter().all(|sample| *sample == 0));
        let full = feedback_samples(false, 100);
        let half = feedback_samples(false, 50);
        for index in 0..RATE * 8 / 1000 {
            assert!((full[index] as i32 - half[index] as i32 * 2).abs() <= 1);
        }
        assert_eq!(feedback_samples(false, 200), full);
    }

    #[test]
    #[ignore = "Plays the start and stop cues on the locally configured output device"]
    fn local_bean_feedback_plays_both_complete_cues() {
        let preferences = crate::settings::Settings::load().unwrap().preferences;
        play_feedback(&preferences.output_device, preferences.volume, false, None).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(80));
        play_feedback(&preferences.output_device, preferences.volume, true, None).unwrap();
    }
}

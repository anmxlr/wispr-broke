use anyhow::{Result, bail};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::mpsc::Sender;
pub const RATE: usize = 16000;
pub type AudioPacket = Result<Vec<f32>>;
pub const CHUNK: usize = RATE / 50;
pub fn devices(input: bool) -> Result<Vec<serde_json::Value>> {
    if !input {
        return Ok(Vec::new());
    }
    let host = cpal::default_host();
    let default = host.default_input_device().and_then(|d| d.name().ok());
    Ok(host.input_devices()?.filter_map(|d|{
        let name=d.name().ok()?;
        Some(serde_json::json!({"id":name,"name":name,"isDefault":Some(&name)==default.as_ref(),"channels":d.default_input_config().ok()?.channels()}))
    }).collect())
}
pub fn capture(
    tx: Sender<AudioPacket>,
    prefs: &crate::preferences::Preferences,
) -> Result<cpal::Stream> {
    let host = cpal::default_host();
    let chosen = if prefs.microphone.is_empty() {
        host.default_input_device()
    } else {
        host.input_devices()?
            .find(|d| d.name().ok().as_ref() == Some(&prefs.microphone))
    };
    let Some(device) = chosen else {
        bail!("No microphone found")
    };
    let config = device.default_input_config()?;
    anyhow::ensure!(
        prefs.input_channel <= config.channels() as usize,
        "Choose an available input channel."
    );
    let stream = match config.sample_format() {
        cpal::SampleFormat::F32 => build::<f32>(&device, config.into(), tx, prefs.input_channel)?,
        cpal::SampleFormat::I16 => build::<i16>(&device, config.into(), tx, prefs.input_channel)?,
        cpal::SampleFormat::U16 => build::<u16>(&device, config.into(), tx, prefs.input_channel)?,
        _ => bail!("Unsupported microphone format"),
    };
    stream.play()?;
    Ok(stream)
}
fn build<T: cpal::SizedSample + Copy>(
    device: &cpal::Device,
    c: cpal::StreamConfig,
    tx: Sender<AudioPacket>,
    channel: usize,
) -> Result<cpal::Stream>
where
    f32: cpal::FromSample<T>,
{
    use cpal::Sample;
    let errors = tx.clone();
    let channels = c.channels as usize;
    let rate = c.sample_rate.0 as usize;
    let mut phase = 0;
    let mut sum = 0.;
    let mut count = 0;
    Ok(device.build_input_stream(
        &c,
        move |data: &[T], _| {
            let mut out = Vec::new();
            for frame in data.chunks_exact(channels) {
                sum += if channel == 0 {
                    frame.iter().map(|x| f32::from_sample(*x)).sum::<f32>() / channels as f32
                } else {
                    f32::from_sample(frame[channel - 1])
                };
                count += 1;
                phase += RATE;
                if phase >= rate {
                    while phase >= rate {
                        out.push(sum / count as f32);
                        phase -= rate;
                    }
                    sum = 0.;
                    count = 0;
                }
            }
            let _ = tx.send(Ok(out));
        },
        move |err| {
            let _ = errors.send(Err(err.into()));
        },
        None,
    )?)
}

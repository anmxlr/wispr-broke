use anyhow::{Result, bail};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::mpsc::Sender;
pub const RATE: usize = 16000;
pub type AudioPacket = Result<Vec<f32>>;
pub fn capture(tx: Sender<AudioPacket>) -> Result<cpal::Stream> {
    let Some(device) = cpal::default_host().default_input_device() else {
        bail!("No microphone found")
    };
    let config = device.default_input_config()?;
    let stream = match config.sample_format() {
        cpal::SampleFormat::F32 => build::<f32>(&device, config.into(), tx)?,
        cpal::SampleFormat::I16 => build::<i16>(&device, config.into(), tx)?,
        cpal::SampleFormat::U16 => build::<u16>(&device, config.into(), tx)?,
        _ => bail!("Unsupported microphone format"),
    };
    stream.play()?;
    Ok(stream)
}
fn build<T: cpal::SizedSample + Copy>(
    device: &cpal::Device,
    c: cpal::StreamConfig,
    tx: Sender<AudioPacket>,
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
                sum += frame.iter().map(|x| f32::from_sample(*x)).sum::<f32>() / channels as f32;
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

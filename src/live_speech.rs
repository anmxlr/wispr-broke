use crate::{
    audio::{AudioPacket, RATE},
    preview::Preview,
};
use anyhow::Result;

const FRAME: usize = RATE * 30 / 1000;
const PAUSE_FRAMES: usize = 20;
const FIRST_PREVIEW: usize = FRAME * 8; // 240 ms for the first partial.
const PREVIEW_INTERVAL: usize = FRAME * 12; // 360 ms steady state, with cost-based backoff.
// Start a final-quality decode during a natural pause. Reuse only when
// every subsequent sample stays below a conservative -60 dBFS ceiling.
const QUIET_TAIL: usize = RATE / 10;
const QUIET_PEAK: f32 = 0.001;
const SLOW_INTERVAL: usize = RATE * 3 / 2;
const MIN_CHUNK: usize = RATE * 3;
const MAX_CHUNK: usize = RATE * 12;

pub fn recognize(
    packets: impl IntoIterator<Item = AudioPacket>,
    mut decode: impl FnMut(&[f32]) -> Result<String>,
    mut update: impl FnMut(Preview),
    detect_voice: bool,
) -> Result<String> {
    let mut samples = Vec::new();
    let mut scanner = Scanner::default();
    let mut settled = String::new();
    let mut preview_at = FIRST_PREVIEW;
    let mut last = Preview::default();
    let mut audible = !detect_voice;
    let mut retry_full = false;
    let mut decoded_range = None;
    let mut last_sound = 0;
    let mut attempted_pause = None;
    for packet in packets {
        let packet = packet?;
        audible |= audible_samples(&packet);
        if let Some(i) = packet.iter().rposition(|v| v.abs() >= QUIET_PEAK) {
            last_sound = samples.len() + i + 1;
        }
        samples.extend(packet);
        if retry_full {
            continue;
        }
        while let Some((start, end)) = scanner.next_chunk(&samples, detect_voice) {
            preview_at = end + PREVIEW_INTERVAL;
            decoded_range = None;
            match decode(&samples[start..end]) {
                Ok(text) => {
                    append(&mut settled, &text);
                    publish(
                        &mut last,
                        Preview {
                            settled: settled.clone(),
                            pending: String::new(),
                        },
                        &mut update,
                    );
                }
                Err(_) => {
                    retry_full = true;
                    break;
                }
            }
        }
        let paused = detect_voice && samples.len() - last_sound >= QUIET_TAIL;
        let new_pause = paused && attempted_pause != Some(last_sound);
        if !retry_full
            && scanner.speech
            && (new_pause || (!paused && scanner.examined >= preview_at))
            && scanner.examined - scanner.start >= FIRST_PREVIEW
        {
            if paused {
                attempted_pause = Some(last_sound);
            }
            let started = std::time::Instant::now();
            // Continuous speech still gets a preview. At the next pause, decode this segment once
            // more with its full context and only then commit it to the final transcript.
            let preview = decode(&samples[scanner.start..]);
            // Back off on slower devices or long segments to avoid a preview backlog.
            let cost = (started.elapsed().as_secs_f32() * RATE as f32) as usize;
            preview_at = samples.len()
                + if samples.len() < PREVIEW_INTERVAL
                    && !preview.as_ref().is_ok_and(|text| !text.trim().is_empty())
                {
                    // A short first syllable may be insufficient for the decoder.
                    (cost * 3).max(PREVIEW_INTERVAL - samples.len())
                } else if preview.is_ok() {
                    (cost * 3).max(PREVIEW_INTERVAL)
                } else {
                    SLOW_INTERVAL
                };
            if let Ok(text) = preview {
                decoded_range = (!text.trim().is_empty()).then_some(scanner.start..samples.len());
                let mut pending = String::new();
                if !settled.is_empty() && !text.trim().is_empty() {
                    pending.push(' ');
                }
                pending.push_str(text.trim());
                publish(
                    &mut last,
                    Preview {
                        settled: settled.clone(),
                        pending,
                    },
                    &mut update,
                );
            }
        }
    }
    if !audible {
        return Ok(String::new());
    }
    if !retry_full {
        let remaining = if settled.is_empty() && !scanner.speech {
            &samples
        } else {
            &samples[scanner.start..]
        };
        // A single new non-quiet sample invalidates the cached transcript.
        // Without VAD we require the exact end, even for digital silence.
        if decoded_range.is_some_and(|range| {
            range.start == samples.len() - remaining.len()
                && (range.end == samples.len()
                    || (detect_voice
                        && range.end >= last_sound
                        && samples.len() - last_sound >= QUIET_TAIL))
        }) {
            append(&mut settled, &last.pending);
        } else if audible_samples(remaining) || !detect_voice {
            match decode(remaining) {
                Ok(text) => append(&mut settled, &text),
                Err(_) => retry_full = true,
            }
        }
    }
    if retry_full {
        decode(&samples)
    } else {
        Ok(settled)
    }
}

fn audible_samples(samples: &[f32]) -> bool {
    samples.iter().any(|sample| sample.abs() >= 0.005)
}

fn append(transcript: &mut String, text: &str) {
    let text = text.trim();
    if text.is_empty() {
        return;
    }
    if !transcript.is_empty() {
        transcript.push(' ');
    }
    transcript.push_str(text);
}

fn publish(last: &mut Preview, next: Preview, update: &mut impl FnMut(Preview)) {
    if *last != next {
        *last = next.clone();
        update(next);
    }
}

struct Scanner {
    start: usize,
    examined: usize,
    quiet_frames: usize,
    noise: f32,
    speech: bool,
}

impl Default for Scanner {
    fn default() -> Self {
        Self {
            start: 0,
            examined: 0,
            quiet_frames: 0,
            noise: 0.004,
            speech: false,
        }
    }
}

impl Scanner {
    fn next_chunk(&mut self, samples: &[f32], detect_voice: bool) -> Option<(usize, usize)> {
        while self.examined + FRAME <= samples.len() {
            let frame = &samples[self.examined..self.examined + FRAME];
            self.examined += FRAME;
            let rms =
                (frame.iter().map(|sample| sample * sample).sum::<f32>() / FRAME as f32).sqrt();
            if !detect_voice || rms > (self.noise * 3.0).max(0.012) {
                self.speech = true;
                self.quiet_frames = 0;
            } else {
                self.quiet_frames += 1;
                self.noise = rms.min(self.noise * 0.995 + rms * 0.005);
                if !self.speech && self.quiet_frames >= PAUSE_FRAMES {
                    self.start = self.examined - PAUSE_FRAMES / 2 * FRAME;
                }
            }
            let length = self.examined - self.start;
            let paused = self.quiet_frames >= PAUSE_FRAMES && length >= MIN_CHUNK;
            if self.speech && (paused || length >= MAX_CHUNK) {
                // Split in the middle of a quiet gap to keep padding on both sides.
                let end = if paused {
                    self.examined - PAUSE_FRAMES / 2 * FRAME
                } else {
                    self.examined
                };
                let start = self.start;
                self.start = end;
                self.quiet_frames = (self.examined - end) / FRAME;
                self.speech = false;
                return Some((start, end));
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn first_preview_uses_the_whole_packet_at_240_ms() {
        let mut previews = Vec::new();
        let mut calls = 0;
        let result = recognize(
            (0..19).map(|_| Ok(vec![0.1; RATE / 50])),
            |pcm| {
                calls += 1;
                Ok(pcm.len().to_string())
            },
            |preview| previews.push(preview.pending),
            true,
        )
        .unwrap();
        assert_eq!(previews, [FIRST_PREVIEW.to_string()]);
        assert_eq!(result, (RATE * 380 / 1000).to_string());
        assert_eq!(calls, 2);
    }

    #[test]
    fn empty_early_preview_retries_and_never_becomes_a_final_result() {
        for tail in [0, PREVIEW_INTERVAL - FIRST_PREVIEW] {
            let mut calls = 0;
            let mut shown = Vec::new();
            let result = recognize(
                [Ok(vec![0.1; FIRST_PREVIEW]), Ok(vec![0.1; tail])],
                |_| {
                    calls += 1;
                    Ok(if calls == 1 {
                        String::new()
                    } else {
                        "hello".into()
                    })
                },
                |preview| shown.push(preview.pending),
                true,
            )
            .unwrap();
            assert_eq!(calls, 2);
            assert_eq!(result, "hello");
            if tail > 0 {
                assert_eq!(shown, ["hello"]);
            }
        }
    }

    #[test]
    fn exact_preview_is_reused_but_new_audio_is_always_decoded() {
        for tail in [0, 1] {
            let mut calls = 0;
            let text = recognize(
                [Ok(vec![0.1; PREVIEW_INTERVAL]), Ok(vec![0.2; tail])],
                |pcm| {
                    calls += 1;
                    Ok(if pcm.ends_with(&[0.2]) {
                        "with tail"
                    } else {
                        "exact"
                    }
                    .into())
                },
                |_| {},
                true,
            )
            .unwrap();
            assert_eq!(calls, 1 + tail);
            assert_eq!(text, if tail == 0 { "exact" } else { "with tail" });
        }
    }

    #[test]
    fn pause_finishes_before_release_but_an_extra_syllable_is_not_lost() {
        for tail in [0.0, 0.002, 0.1] {
            let ended = Cell::new(false);
            let frames = [
                Ok(vec![0.1; RATE / 2]),
                Ok(vec![0.0; QUIET_TAIL]),
                Ok(vec![0.0001; RATE / 4]),
                Ok(vec![tail; 1]),
            ];
            let packets = frames.into_iter().chain(std::iter::from_fn(|| {
                ended.set(true);
                None
            }));
            let mut calls = 0;
            let text = recognize(
                packets,
                |_| {
                    calls += 1;
                    Ok(if ended.get() {
                        "last syllable"
                    } else if calls == 1 {
                        "partial"
                    } else {
                        "ready"
                    }
                    .into())
                },
                |_| {},
                true,
            )
            .unwrap();
            assert_eq!(calls, if tail == 0.0 { 2 } else { 3 });
            assert_eq!(
                text,
                if tail == 0.0 {
                    "ready"
                } else {
                    "last syllable"
                }
            );
        }
    }
    #[test]
    fn previews_continuous_speech_before_recording_stops() {
        let ended = Cell::new(false);
        let packets = (0..20)
            .map(|_| Ok(vec![0.1; RATE / 5]))
            .chain(std::iter::from_fn(|| {
                ended.set(true);
                None
            }));
        let mut previews = Vec::new();
        let final_text = recognize(
            packets,
            |pcm| {
                Ok(if pcm.len() < RATE * 4 {
                    "partial"
                } else {
                    "finished words"
                }
                .into())
            },
            |preview| {
                assert!(!ended.get());
                previews.push(preview.pending);
            },
            true,
        )
        .unwrap();
        assert_eq!(previews, ["partial", "finished words"]);
        assert_eq!(final_text, "finished words");
    }

    #[test]
    fn commits_a_pause_and_appends_the_tail_without_repeating_words() {
        let first = vec![0.1; RATE * 3];
        let gap = vec![0.0; FRAME * PAUSE_FRAMES];
        let second = vec![0.2; RATE];
        let mut committed = Vec::new();
        let result = recognize(
            [Ok(first), Ok(gap), Ok(second)],
            |pcm| {
                Ok(if pcm.contains(&0.2) {
                    "second part"
                } else {
                    "first part"
                }
                .into())
            },
            |preview| {
                if !preview.settled.is_empty() && preview.pending.is_empty() {
                    committed.push(preview.settled);
                }
            },
            true,
        )
        .unwrap();
        assert_eq!(committed, ["first part"]);
        assert_eq!(result, "first part second part");
    }

    #[test]
    fn a_failed_chunk_falls_back_to_the_full_recording() {
        let result = recognize(
            [Ok(vec![0.1; RATE * 3]), Ok(vec![0.0; RATE])],
            |pcm| {
                if pcm.len() == RATE * 4 {
                    Ok("complete".into())
                } else {
                    anyhow::bail!("chunk error")
                }
            },
            |_| {},
            true,
        )
        .unwrap();
        assert_eq!(result, "complete");
    }
}

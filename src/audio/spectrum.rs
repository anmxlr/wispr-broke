use super::{RATE, SPECTRUM_BANDS, Spectrum};

const SIZE: usize = 1024; // 64 ms at the capture sample rate.
const LOW_HZ: f32 = 80.0;
const HIGH_HZ: f32 = 7600.0;

/// A Hann-windowed FFT of the current input, with fixed low-to-high frequency bars.
/// All buffers are reused; this never changes the audio sent to transcription.
pub(super) struct Analyzer {
    samples: [f32; SIZE],
    window: [f32; SIZE],
    real: [f32; SIZE],
    imaginary: [f32; SIZE],
    edges: [usize; SPECTRUM_BANDS + 1],
    cursor: usize,
    until_update: usize,
    window_len: usize,
}

impl Default for Analyzer {
    fn default() -> Self {
        Self {
            samples: [0.0; SIZE],
            window: std::array::from_fn(|i| {
                0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / SIZE as f32).cos()
            }),
            real: [0.0; SIZE],
            imaginary: [0.0; SIZE],
            edges: std::array::from_fn(|i| {
                let hz = LOW_HZ * (HIGH_HZ / LOW_HZ).powf(i as f32 / SPECTRUM_BANDS as f32);
                (hz * SIZE as f32 / RATE as f32).round() as usize
            }),
            cursor: 0,
            // A half-filled first window gives immediate feedback. Subsequent frames use the full FFT.
            until_update: SIZE / 2,
            window_len: SIZE / 2,
        }
    }
}

impl Analyzer {
    pub fn push(&mut self, samples: &[f32], publish: &mut impl FnMut(Spectrum)) {
        for &sample in samples {
            self.samples[self.cursor] = sample;
            self.cursor = (self.cursor + 1) % SIZE;
            self.until_update -= 1;
            if self.until_update == 0 {
                publish(self.analyze());
                self.window_len = SIZE;
                self.until_update = RATE / 20; // 20 updates per second.
            }
        }
    }

    fn analyze(&mut self) -> Spectrum {
        // The first block is contiguous. Zero-pad it after applying a shorter
        // Hann window so it has the same gain and frequency bins as later blocks.
        let len = self.window_len;
        let stride = SIZE / len;
        let first = (self.cursor + SIZE - len) % SIZE;
        let mean = self.samples[..len].iter().sum::<f32>() / len as f32;
        for i in 0..SIZE {
            let reversed = i.reverse_bits() >> (usize::BITS - SIZE.ilog2());
            self.real[reversed] = if i < len {
                (self.samples[(first + i) % SIZE] - mean) * self.window[i * stride]
            } else {
                0.0
            };
            self.imaginary[reversed] = 0.0;
        }
        let mut length = 2;
        while length <= SIZE {
            let angle = -std::f32::consts::TAU / length as f32;
            let (step_im, step_re) = angle.sin_cos();
            for start in (0..SIZE).step_by(length) {
                let (mut twiddle_re, mut twiddle_im) = (1.0, 0.0);
                for offset in 0..length / 2 {
                    let even = start + offset;
                    let odd = even + length / 2;
                    let re = self.real[odd] * twiddle_re - self.imaginary[odd] * twiddle_im;
                    let im = self.real[odd] * twiddle_im + self.imaginary[odd] * twiddle_re;
                    self.real[odd] = self.real[even] - re;
                    self.imaginary[odd] = self.imaginary[even] - im;
                    self.real[even] += re;
                    self.imaginary[even] += im;
                    (twiddle_re, twiddle_im) = (
                        twiddle_re * step_re - twiddle_im * step_im,
                        twiddle_re * step_im + twiddle_im * step_re,
                    );
                }
            }
            length *= 2;
        }
        std::array::from_fn(|band| {
            let power = (self.edges[band]..self.edges[band + 1])
                .map(|bin| self.real[bin].powi(2) + self.imaginary[bin].powi(2))
                .fold(0.0, f32::max);
            let amplitude = power.sqrt() * 4.0 / len as f32;
            let decibels = 20.0 * amplitude.max(1e-9).log10();
            ((decibels + 65.0) / 50.0).clamp(0.0, 1.0)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f32, count: usize) -> Vec<f32> {
        (0..count)
            .map(|i| 0.05 * (std::f32::consts::TAU * hz * i as f32 / RATE as f32).sin())
            .collect()
    }

    fn strongest(bands: Spectrum) -> usize {
        bands
            .iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| a.total_cmp(b))
            .unwrap()
            .0
    }

    #[test]
    fn first_meter_update_needs_only_32_ms() {
        let mut frames = vec![];
        Analyzer::default().push(&tone(1000.0, RATE * 32 / 1000), &mut |levels| {
            frames.push(levels)
        });
        assert_eq!(frames.len(), 1);
        assert!(frames[0][strongest(frames[0])] > 0.7);
    }

    #[test]
    fn tones_light_their_frequency_bands_instead_of_moving_across_bars() {
        for hz in [125.0_f32, 1000.0, 4000.0] {
            let expected =
                ((hz / LOW_HZ).ln() / (HIGH_HZ / LOW_HZ).ln() * SPECTRUM_BANDS as f32) as usize;
            let mut analyzer = Analyzer::default();
            let mut updates = Vec::new();
            analyzer.push(&tone(hz, RATE / 2), &mut |bands| updates.push(bands));
            assert!(updates.len() >= 8);
            for bands in updates {
                assert_eq!(strongest(bands), expected);
                assert!(bands[expected] > 0.7);
                assert!(
                    bands
                        .iter()
                        .all(|level| level.is_finite() && (0.0..=1.0).contains(level))
                );
            }
        }
    }

    #[test]
    fn changing_pitch_replaces_the_spectrum_and_silence_clears_it() {
        let mut analyzer = Analyzer::default();
        let mut last = [0.0; SPECTRUM_BANDS];
        analyzer.push(&tone(125.0, RATE / 5), &mut |bands| last = bands);
        let low = strongest(last);
        analyzer.push(&tone(4000.0, RATE / 5), &mut |bands| last = bands);
        assert!(strongest(last) > low);
        assert!(last[low] < 0.01);
        analyzer.push(&vec![0.0; SIZE * 2], &mut |bands| last = bands);
        assert_eq!(last, [0.0; SPECTRUM_BANDS]);
        analyzer.push(&vec![0.1; SIZE * 2], &mut |bands| last = bands);
        assert_eq!(last, [0.0; SPECTRUM_BANDS]); // DC offset is not a frequency peak.
    }

    #[test]
    fn spectrum_is_independent_of_microphone_packet_boundaries() {
        let samples = tone(1000.0, RATE / 2);
        let mut complete = Vec::new();
        Analyzer::default().push(&samples, &mut |bands| complete.push(bands));
        let mut fragmented = Vec::new();
        let mut analyzer = Analyzer::default();
        for packet in samples.chunks(137) {
            analyzer.push(packet, &mut |bands| fragmented.push(bands));
        }
        assert_eq!(complete, fragmented);
    }
}

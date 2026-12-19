use super::RATE;

pub(super) const TIMEOUT_SECONDS: usize = 5;
const FRAME: usize = RATE / 50; // 20 ms, independent of WASAPI packet boundaries.
const QUIET_FRAMES: usize = TIMEOUT_SECONDS * RATE / FRAME;
const VOICED_FRAMES: usize = 3; // Ignore isolated clicks when resetting the timeout.

/// Lightweight energy-based silence detection on the selected mono input.
/// Low steady background noise is tracked separately from sustained activity.
pub(super) struct SilenceTimeout {
    samples: usize,
    energy: f32,
    noise: f32,
    quiet: usize,
    voiced: usize,
}

impl Default for SilenceTimeout {
    fn default() -> Self {
        Self {
            samples: 0,
            energy: 0.0,
            noise: 0.001,
            quiet: 0,
            voiced: 0,
        }
    }
}

impl SilenceTimeout {
    pub fn observe(&mut self, samples: &[f32]) -> bool {
        for sample in samples {
            self.energy += sample * sample;
            self.samples += 1;
            if self.samples != FRAME {
                continue;
            }
            let rms = (self.energy / FRAME as f32).sqrt();
            self.samples = 0;
            self.energy = 0.0;
            if rms > (self.noise * 3.0).max(0.006) {
                self.voiced = (self.voiced + 1).min(VOICED_FRAMES);
                if self.voiced == VOICED_FRAMES {
                    self.quiet = 0;
                }
            } else {
                self.voiced = 0;
                self.quiet += 1;
                self.noise = self.noise * 0.99 + rms * 0.01;
            }
            if self.quiet >= QUIET_FRAMES && self.voiced == 0 {
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initial_silence_stops_at_five_seconds_across_packet_boundaries() {
        let mut timeout = SilenceTimeout::default();
        let quiet = vec![0.0; RATE * TIMEOUT_SECONDS - 1];
        for packet in quiet.chunks(137) {
            assert!(!timeout.observe(packet));
        }
        assert!(timeout.observe(&[0.0]));
    }

    #[test]
    fn speech_resets_the_timeout_and_normal_pauses_keep_recording() {
        let mut timeout = SilenceTimeout::default();
        let pause = vec![0.0; RATE * 4];
        let speech = vec![0.03; RATE / 2];
        for _ in 0..4 {
            assert!(!timeout.observe(&pause));
            assert!(!timeout.observe(&speech));
        }
        assert!(!timeout.observe(&vec![0.0; RATE * TIMEOUT_SECONDS - 1]));
        assert!(timeout.observe(&[0.0]));
    }

    #[test]
    fn quiet_noise_and_a_single_click_do_not_reset_the_timeout() {
        let mut timeout = SilenceTimeout::default();
        assert!(!timeout.observe(&vec![0.003; RATE * 4]));
        assert!(!timeout.observe(&vec![0.1; FRAME]));
        assert!(timeout.observe(&vec![0.003; RATE]));
    }
}

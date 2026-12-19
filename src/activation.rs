const HOLD_THRESHOLD_MS: u32 = 300;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Activation {
    Pressed(u32),
    Latched,
    Finished,
}

impl Activation {
    pub fn released(self, timestamp: u32) -> Self {
        match self {
            Self::Pressed(pressed_at) if timestamp.wrapping_sub(pressed_at) < HOLD_THRESHOLD_MS => {
                Self::Latched
            }
            Self::Pressed(_) => Self::Finished,
            state => state,
        }
    }

    pub fn recording(self) -> bool {
        self != Self::Finished
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tap_keeps_recording_until_the_next_press() {
        let state = Activation::Pressed(1000).released(1299);
        assert_eq!(state, Activation::Latched);
        assert!(state.released(2000).recording());
    }

    #[test]
    fn releasing_a_hold_finishes_at_the_threshold() {
        assert_eq!(
            Activation::Pressed(1000).released(1300),
            Activation::Finished
        );
        assert!(!Activation::Pressed(1000).released(2000).recording());
    }

    #[test]
    fn compares_windows_message_times_across_tick_wrap() {
        assert_eq!(
            Activation::Pressed(u32::MAX - 100).released(50),
            Activation::Latched
        );
        assert_eq!(
            Activation::Pressed(u32::MAX - 100).released(300),
            Activation::Finished
        );
    }
}

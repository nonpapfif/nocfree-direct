#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BacklightCommand {
    Toggle,
    Down,
    Up,
    Idle,
    Wake,
}

pub const AUTO_OFF_SECS: u64 = 30;
// NocFree &'s backlight input did not reproduce intermediate duty levels at 10 kHz.
// 1 kHz stays above visible flicker while giving the external circuit time to settle.
pub const BACKLIGHT_PWM_HZ: u32 = 1_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BacklightState {
    pub enabled: bool,
    pub percent: u8,
    timed_out: bool,
}

impl Default for BacklightState {
    fn default() -> Self {
        Self::new()
    }
}

impl BacklightState {
    pub const fn new() -> Self {
        Self {
            enabled: true,
            percent: 20,
            timed_out: false,
        }
    }

    pub fn apply(&mut self, command: BacklightCommand) {
        match command {
            BacklightCommand::Toggle => {
                self.timed_out = false;
                self.enabled = !self.enabled;
            }
            BacklightCommand::Down => {
                self.timed_out = false;
                self.percent = self.percent.saturating_sub(20);
            }
            BacklightCommand::Up => {
                self.timed_out = false;
                self.percent = self.percent.saturating_add(20).min(100);
            }
            BacklightCommand::Idle => self.timed_out = true,
            BacklightCommand::Wake => self.timed_out = false,
        }
    }

    pub const fn duty(self, max: u16) -> u16 {
        let active = if self.enabled && !self.timed_out {
            // Linear remains available for hardware comparison; ANSI defaults to the
            // perceptual curve because its upper levels were less compressed by eye.
            #[cfg(not(feature = "backlight-perceptual"))]
            {
                (max as u32 * self.percent as u32 / 100) as u16
            }
            #[cfg(feature = "backlight-perceptual")]
            {
                let percent = self.percent as u32;
                (max as u32 * percent * percent / 10_000) as u16
            }
        } else {
            0
        };
        // SimplePwm emits inverted nRF polarity; ZMK verified normal polarity on P0.20.
        max - active
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backlight_uses_selected_curve() {
        let mut state = BacklightState::default();
        assert_eq!(BACKLIGHT_PWM_HZ, 1_000);
        state.apply(BacklightCommand::Down);
        let mut duties = [0; 6];
        for duty in &mut duties {
            *duty = state.duty(1_000);
            state.apply(BacklightCommand::Up);
        }
        #[cfg(not(feature = "backlight-perceptual"))]
        assert_eq!(duties, [1_000, 800, 600, 400, 200, 0]);
        #[cfg(feature = "backlight-perceptual")]
        assert_eq!(duties, [1_000, 960, 840, 640, 360, 0]);
        assert!(duties.windows(2).all(|pair| pair[0] > pair[1]));

        state = BacklightState::default();
        state.apply(BacklightCommand::Down);
        assert_eq!(state.duty(100), 100);
        state.apply(BacklightCommand::Toggle);
        assert_eq!(state.duty(100), 100);
        state.apply(BacklightCommand::Up);
        assert_eq!(state.duty(100), 100);
        state.apply(BacklightCommand::Toggle);
        #[cfg(not(feature = "backlight-perceptual"))]
        assert_eq!(state.duty(100), 80);
        #[cfg(feature = "backlight-perceptual")]
        assert_eq!(state.duty(100), 96);
        for _ in 0..10 {
            state.apply(BacklightCommand::Up);
        }
        assert_eq!(state.duty(100), 0);
    }

    #[test]
    fn auto_off_wakes_without_overriding_the_manual_setting() {
        assert_eq!(AUTO_OFF_SECS, 30);
        let mut state = BacklightState::default();
        state.apply(BacklightCommand::Idle);
        assert_eq!(state.duty(1_000), 1_000);
        state.apply(BacklightCommand::Wake);
        #[cfg(not(feature = "backlight-perceptual"))]
        assert_eq!(state.duty(1_000), 800);
        #[cfg(feature = "backlight-perceptual")]
        assert_eq!(state.duty(1_000), 960);

        state.apply(BacklightCommand::Toggle);
        state.apply(BacklightCommand::Idle);
        state.apply(BacklightCommand::Wake);
        assert_eq!(state.duty(1_000), 1_000);
    }
}

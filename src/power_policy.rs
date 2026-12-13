pub const LINK_SLEEP_SECS: u64 = 10 * 60;
pub const DEEP_SLEEP_SECS: u64 = 2 * 60 * 60;
pub const DEEP_SLEEP_PREP_MS: u64 = 300;
pub const IDLE_POLL_MS: u64 = 1_000;
pub const WAKE_REPLAY_MS: u64 = 5_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IdleTier {
    Active,
    LinkSleep,
    SystemOff,
}

pub const fn idle_tier(idle_ms: u64) -> IdleTier {
    if idle_ms >= DEEP_SLEEP_SECS * 1_000 {
        IdleTier::SystemOff
    } else if idle_ms >= LINK_SLEEP_SECS * 1_000 {
        IdleTier::LinkSleep
    } else {
        IdleTier::Active
    }
}

pub const fn next_check_ms(idle_ms: u64) -> u64 {
    match idle_tier(idle_ms) {
        IdleTier::Active => LINK_SLEEP_SECS * 1_000 - idle_ms,
        _ => IDLE_POLL_MS,
    }
}

pub const fn should_link_sleep(usb_power: bool, pairing: bool) -> bool {
    !usb_power && !pairing
}

pub const fn should_system_off(
    usb_power: bool,
    pairing: bool,
    wake_pin_high: bool,
    divider_on: bool,
) -> bool {
    should_link_sleep(usb_power, pairing) && wake_pin_high && !divider_on
}

pub const fn replays_wake_frames(wake_pending: bool, since_wake_ms: u64) -> bool {
    wake_pending && since_wake_ms <= WAKE_REPLAY_MS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_tiers_are_ten_minutes_link_sleep_then_two_hours_system_off() {
        assert_eq!(LINK_SLEEP_SECS, 600);
        assert_eq!(DEEP_SLEEP_SECS, 7_200);
        assert_eq!(DEEP_SLEEP_PREP_MS, 300);
        assert_eq!(idle_tier(0), IdleTier::Active);
        assert_eq!(idle_tier(599_999), IdleTier::Active);
        assert_eq!(idle_tier(600_000), IdleTier::LinkSleep);
        assert_eq!(idle_tier(7_199_999), IdleTier::LinkSleep);
        assert_eq!(idle_tier(7_200_000), IdleTier::SystemOff);
        assert_eq!(idle_tier(u64::MAX), IdleTier::SystemOff);
    }

    #[test]
    fn active_waits_until_link_sleep_and_sleep_tiers_poll_each_second() {
        assert_eq!(next_check_ms(0), 600_000);
        assert_eq!(next_check_ms(599_000), 1_000);
        assert_eq!(next_check_ms(600_000), IDLE_POLL_MS);
        assert_eq!(next_check_ms(7_200_000), IDLE_POLL_MS);
    }

    #[test]
    fn link_sleep_needs_battery_power_and_no_pairing_window() {
        assert!(should_link_sleep(false, false));
        assert!(!should_link_sleep(true, false));
        assert!(!should_link_sleep(false, true));
    }

    #[test]
    fn system_off_requires_battery_idle_and_an_armed_key_wake_line() {
        assert!(should_system_off(false, false, true, false));
        assert!(!should_system_off(true, false, true, false));
        assert!(!should_system_off(false, true, true, false));
        assert!(!should_system_off(false, false, false, false));
        assert!(!should_system_off(false, false, true, true));
    }

    #[test]
    fn wake_frames_replay_only_for_a_link_that_comes_up_within_five_seconds() {
        assert!(replays_wake_frames(true, 0));
        assert!(replays_wake_frames(true, 5_000));
        assert!(!replays_wake_frames(true, 5_001));
        assert!(!replays_wake_frames(false, 0));
    }
}

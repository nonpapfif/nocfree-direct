pub const LINK_SLEEP_SECS: u64 = 10 * 60;
pub const IDLE_POLL_MS: u64 = 1_000;
pub const WAKE_REPLAY_MS: u64 = 5_000;

pub const fn link_sleep_idle(idle_ms: u64) -> bool {
    idle_ms >= LINK_SLEEP_SECS * 1_000
}

pub const fn next_check_ms(idle_ms: u64) -> u64 {
    if link_sleep_idle(idle_ms) {
        IDLE_POLL_MS
    } else {
        LINK_SLEEP_SECS * 1_000 - idle_ms
    }
}

pub const fn should_link_sleep(usb_power: bool, pairing: bool) -> bool {
    !usb_power && !pairing
}

pub const fn replays_wake_frames(wake_pending: bool, since_wake_ms: u64) -> bool {
    wake_pending && since_wake_ms <= WAKE_REPLAY_MS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_sleep_starts_after_ten_idle_minutes_and_never_ends_in_system_off() {
        assert_eq!(LINK_SLEEP_SECS, 600);
        assert!(!link_sleep_idle(0));
        assert!(!link_sleep_idle(599_999));
        assert!(link_sleep_idle(600_000));
        assert!(link_sleep_idle(u64::MAX));
    }

    #[test]
    fn active_waits_until_link_sleep_and_link_sleep_polls_each_second() {
        assert_eq!(next_check_ms(0), 600_000);
        assert_eq!(next_check_ms(599_000), 1_000);
        assert_eq!(next_check_ms(600_000), IDLE_POLL_MS);
        assert_eq!(next_check_ms(u64::MAX), IDLE_POLL_MS);
    }

    #[test]
    fn link_sleep_needs_battery_power_and_no_pairing_window() {
        assert!(should_link_sleep(false, false));
        assert!(!should_link_sleep(true, false));
        assert!(!should_link_sleep(false, true));
    }

    #[test]
    fn wake_frames_replay_only_for_a_link_that_comes_up_within_five_seconds() {
        assert!(replays_wake_frames(true, 0));
        assert!(replays_wake_frames(true, 5_000));
        assert!(!replays_wake_frames(true, 5_001));
        assert!(!replays_wake_frames(false, 0));
    }
}

pub const FAST_INTERVAL_UNITS: u32 = 32;
pub const MEDIUM_INTERVAL_UNITS: u32 = 400;
pub const SLOW_INTERVAL_UNITS: u32 = 1_600;
pub const FAST_MS: u64 = 10_000;
pub const MEDIUM_END_MS: u64 = 60_000;
pub const PAIRING_END_MS: u64 = 120_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Plan {
    Advertise {
        interval_units: u32,
        remaining_ms: Option<u64>,
    },
    Stop,
}

pub const fn plan(elapsed_ms: u64, pairing: bool) -> Plan {
    if pairing && elapsed_ms >= PAIRING_END_MS {
        return Plan::Stop;
    }
    let (interval_units, stage_end) = if elapsed_ms < FAST_MS {
        (FAST_INTERVAL_UNITS, Some(FAST_MS))
    } else if elapsed_ms < MEDIUM_END_MS {
        (MEDIUM_INTERVAL_UNITS, Some(MEDIUM_END_MS))
    } else {
        (SLOW_INTERVAL_UNITS, None)
    };
    let end = match (stage_end, pairing) {
        (Some(stage), true) => Some(if stage < PAIRING_END_MS {
            stage
        } else {
            PAIRING_END_MS
        }),
        (Some(stage), false) => Some(stage),
        (None, true) => Some(PAIRING_END_MS),
        (None, false) => None,
    };
    Plan::Advertise {
        interval_units,
        remaining_ms: match end {
            Some(end) => Some(end - elapsed_ms),
            None => None,
        },
    }
}

pub const fn pairing_window_open(pairing: bool, elapsed_ms: u64) -> bool {
    pairing && elapsed_ms < PAIRING_END_MS
}

#[cfg(test)]
mod tests {
    use super::*;

    fn interval(elapsed_ms: u64, pairing: bool) -> Option<u32> {
        match plan(elapsed_ms, pairing) {
            Plan::Advertise { interval_units, .. } => Some(interval_units),
            Plan::Stop => None,
        }
    }

    #[test]
    fn advertising_slows_from_20_ms_to_250_ms_to_1_s() {
        assert_eq!(FAST_INTERVAL_UNITS as u64 * 625, 20_000);
        assert_eq!(MEDIUM_INTERVAL_UNITS as u64 * 625, 250_000);
        assert_eq!(SLOW_INTERVAL_UNITS as u64 * 625, 1_000_000);
        assert_eq!(interval(0, false), Some(FAST_INTERVAL_UNITS));
        assert_eq!(interval(9_999, false), Some(FAST_INTERVAL_UNITS));
        assert_eq!(interval(10_000, false), Some(MEDIUM_INTERVAL_UNITS));
        assert_eq!(interval(59_999, false), Some(MEDIUM_INTERVAL_UNITS));
        assert_eq!(interval(60_000, false), Some(SLOW_INTERVAL_UNITS));
        assert_eq!(interval(10_000_000, false), Some(SLOW_INTERVAL_UNITS));
    }

    #[test]
    fn each_stage_reports_the_time_left_before_the_next_one() {
        assert_eq!(
            plan(4_000, false),
            Plan::Advertise {
                interval_units: FAST_INTERVAL_UNITS,
                remaining_ms: Some(6_000)
            }
        );
        assert_eq!(
            plan(15_000, false),
            Plan::Advertise {
                interval_units: MEDIUM_INTERVAL_UNITS,
                remaining_ms: Some(45_000)
            }
        );
        assert_eq!(
            plan(70_000, false),
            Plan::Advertise {
                interval_units: SLOW_INTERVAL_UNITS,
                remaining_ms: None
            }
        );
    }

    #[test]
    fn pairing_mode_advertising_stops_after_120_seconds() {
        assert_eq!(interval(119_999, true), Some(SLOW_INTERVAL_UNITS));
        assert_eq!(plan(120_000, true), Plan::Stop);
        assert_eq!(plan(500_000, true), Plan::Stop);
        assert_eq!(
            plan(60_000, true),
            Plan::Advertise {
                interval_units: SLOW_INTERVAL_UNITS,
                remaining_ms: Some(60_000)
            }
        );
        assert_eq!(interval(500_000, false), Some(SLOW_INTERVAL_UNITS));
    }

    #[test]
    fn pairing_window_closes_so_normal_sleep_rules_apply() {
        assert!(pairing_window_open(true, 119_999));
        assert!(!pairing_window_open(true, 120_000));
        assert!(!pairing_window_open(false, 0));
    }
}

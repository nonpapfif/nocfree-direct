pub const LED_TICK_MS: u64 = 100;

pub const fn blink_on(tick: u32) -> bool {
    tick.is_multiple_of(10)
}

pub const fn pairing_led_on(pairing: bool, tick: u32) -> bool {
    pairing && blink_on(tick)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blink_is_one_short_pulse_per_second() {
        let on = (0..30).filter(|tick| blink_on(*tick)).count();
        assert_eq!(on, 3);
        assert_eq!(LED_TICK_MS * 10, 1_000);
    }

    #[test]
    fn leds_are_dark_unless_pairing() {
        assert!(pairing_led_on(true, 0));
        assert!(!pairing_led_on(true, 1));
        assert!((0..100).all(|tick| !pairing_led_on(false, tick)));
    }
}

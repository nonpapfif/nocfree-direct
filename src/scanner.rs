use crate::keymap::{
    EXPANDER_COUNT, EXTRA_LEFT_KEYS, EXTRA_RIGHT_KEYS, LEFT_KEY_COUNT, LEFT_ROW_COUNTS,
    RIGHT_KEY_COUNT, RIGHT_ROW_COUNTS,
};

pub const ACTIVE_SCAN_MS: u16 = 3;
pub const IDLE_SCAN_MS: u16 = 10;
pub const IDLE_SAFETY_SCAN_MS: u16 = 250;
pub const DEBOUNCE_PRESS_MS: u16 = 5;
pub const DEBOUNCE_RELEASE_MS: u16 = 5;
pub const PORT_HOLD_MS: u16 = 100;

pub const fn idle_safety_scan_ms(link_asleep: bool) -> Option<u16> {
    if link_asleep {
        None
    } else {
        Some(IDLE_SAFETY_SCAN_MS)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Half {
    Left,
    Right,
}

impl Half {
    pub const fn row_counts(self) -> [u8; 6] {
        match self {
            Half::Left => LEFT_ROW_COUNTS,
            Half::Right => RIGHT_ROW_COUNTS,
        }
    }

    pub const fn key_count(self) -> usize {
        match self {
            Half::Left => LEFT_KEY_COUNT,
            Half::Right => RIGHT_KEY_COUNT,
        }
    }
}

pub fn decode_pressed(half: Half, port_words: [u16; EXPANDER_COUNT]) -> u64 {
    let counts = half.row_counts();
    let mut pressed = 0_u64;
    let mut local = 0;
    let mut row = 0;
    while row < counts.len() {
        let base_bit = if row & 1 == 0 { 0 } else { 8 };
        let mut column = 0;
        while column < counts[row] {
            let bit = base_bit + column;
            if port_words[row / 2] & (1_u16 << bit) == 0 {
                pressed |= 1_u64 << local;
            }
            local += 1;
            column += 1;
        }
        row += 1;
    }
    let extra = match half {
        Half::Left => EXTRA_LEFT_KEYS,
        Half::Right => EXTRA_RIGHT_KEYS,
    };
    if extra != 0 {
        let extra_word = port_words.get(3).copied().unwrap_or(u16::MAX);
        for bit in 0..extra {
            if extra_word & (1_u16 << bit) == 0 {
                pressed |= 1_u64 << local;
            }
            local += 1;
        }
    }
    debug_assert_eq!(local, half.key_count());
    pressed
}

pub const fn half_snapshot(half: Half, pressed: u64) -> u128 {
    match half {
        Half::Left => pressed as u128,
        Half::Right => (pressed as u128) << LEFT_KEY_COUNT,
    }
}

pub const fn failure_backoff_ms(fail_streak: u8) -> u16 {
    let shift = if fail_streak > 7 { 7 } else { fail_streak };
    let delay = (IDLE_SCAN_MS as u32) << shift;
    if delay > 1000 { 1000 } else { delay as u16 }
}

pub struct PortHold {
    words: [u16; EXPANDER_COUNT],
    missed_ms: [u16; EXPANDER_COUNT * 2],
}

impl Default for PortHold {
    fn default() -> Self {
        const { assert!(EXPANDER_COUNT * 2 <= 8) };
        Self {
            words: [u16::MAX; EXPANDER_COUNT],
            missed_ms: [0; EXPANDER_COUNT * 2],
        }
    }
}

impl PortHold {
    pub fn merge(
        &mut self,
        read: [u16; EXPANDER_COUNT],
        readable: u8,
        elapsed_ms: u16,
    ) -> [u16; EXPANDER_COUNT] {
        for port in 0..EXPANDER_COUNT * 2 {
            let mask = 0xff_u16 << ((port & 1) * 8);
            let word = &mut self.words[port / 2];
            let byte = if readable & (1 << port) != 0 {
                self.missed_ms[port] = 0;
                read[port / 2] & mask
            } else {
                self.missed_ms[port] = self.missed_ms[port].saturating_add(elapsed_ms.max(1));
                if self.missed_ms[port] > PORT_HOLD_MS {
                    mask
                } else {
                    *word & mask
                }
            };
            *word = (*word & !mask) | byte;
        }
        self.words
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DebounceUpdate {
    pub pressed: u128,
    pub changed: u128,
    pub active: bool,
}

pub struct Debouncer<const N: usize> {
    pressed: u128,
    counters_ms: [u16; N],
}

impl<const N: usize> Default for Debouncer<N> {
    fn default() -> Self {
        assert!(N <= 128);
        Self {
            pressed: 0,
            counters_ms: [0; N],
        }
    }
}

impl<const N: usize> Debouncer<N> {
    pub fn update(&mut self, raw_pressed: u128, elapsed_ms: u16) -> DebounceUpdate {
        let elapsed_ms = elapsed_ms.max(1);
        let mut changed = 0;
        let mut active = false;

        for key in 0..N {
            let bit = 1_u128 << key;
            let raw = raw_pressed & bit != 0;
            let latched = self.pressed & bit != 0;
            if raw == latched {
                self.counters_ms[key] = 0;
                continue;
            }

            active = true;
            let credit = if self.counters_ms[key] == 0 {
                elapsed_ms.min(ACTIVE_SCAN_MS)
            } else {
                elapsed_ms
            };
            self.counters_ms[key] = self.counters_ms[key].saturating_add(credit);
            let threshold = if raw {
                DEBOUNCE_PRESS_MS
            } else {
                DEBOUNCE_RELEASE_MS
            };
            if self.counters_ms[key] >= threshold {
                self.pressed ^= bit;
                changed |= bit;
                self.counters_ms[key] = 0;
            }
        }

        DebounceUpdate {
            pressed: self.pressed,
            changed,
            active,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn released_and_pressed_levels_are_active_low() {
        let released = [0xffff; EXPANDER_COUNT];
        let mut first_pressed = released;
        first_pressed[0] = 0xfffe;
        assert_eq!(decode_pressed(Half::Left, released), 0);
        assert_eq!(decode_pressed(Half::Right, released), 0);
        assert_eq!(decode_pressed(Half::Left, first_pressed), 1);
        assert_eq!(decode_pressed(Half::Right, first_pressed), 1);
    }

    #[test]
    fn every_populated_input_resolves_once() {
        for half in [Half::Left, Half::Right] {
            let counts = half.row_counts();
            let mut expected = 0;
            for row in 0..6 {
                for column in 0..counts[row] {
                    let mut words = [0xffff; EXPANDER_COUNT];
                    words[row / 2] &= !(1 << ((row & 1) * 8 + column as usize));
                    assert_eq!(decode_pressed(half, words), 1_u64 << expected);
                    expected += 1;
                }
            }
            let extra = match half {
                Half::Left => EXTRA_LEFT_KEYS,
                Half::Right => EXTRA_RIGHT_KEYS,
            };
            for bit in 0..extra {
                let mut words = [0xffff; EXPANDER_COUNT];
                *words.get_mut(3).expect("extra layout expander") &= !(1 << bit);
                assert_eq!(decode_pressed(half, words), 1_u64 << expected);
                expected += 1;
            }
            assert_eq!(expected, half.key_count());
        }
    }

    #[cfg(feature = "layout-kr")]
    #[test]
    fn kr_scan_matches_official_port_limits() {
        assert_eq!(Half::Right.row_counts(), [8, 8, 8, 7, 8, 7]);
        let released = [u16::MAX; EXPANDER_COUNT];
        let mut unused_right_bit = released;
        unused_right_bit[2] &= !(1 << 15);
        assert_eq!(decode_pressed(Half::Right, unused_right_bit), 0);

        for extra in 0..EXTRA_RIGHT_KEYS {
            let mut words = released;
            words[3] &= !(1 << extra);
            assert_eq!(
                decode_pressed(Half::Right, words),
                1_u64 << (RIGHT_KEY_COUNT - EXTRA_RIGHT_KEYS + extra)
            );
        }
    }

    #[cfg(feature = "layout-kr")]
    #[test]
    fn kr_left_reads_y_and_h_from_the_seventh_standard_port_bits() {
        let released = [u16::MAX; EXPANDER_COUNT];
        let mut y_pressed = released;
        y_pressed[1] &= !(1 << 6);
        let mut h_pressed = released;
        h_pressed[1] &= !(1 << 14);
        let mut absent_extra_port = released;
        absent_extra_port[3] &= !(1 << 0);
        assert_eq!(decode_pressed(Half::Left, y_pressed), 1_u64 << 20);
        assert_eq!(decode_pressed(Half::Left, h_pressed), 1_u64 << 27);
        assert_eq!(decode_pressed(Half::Left, absent_extra_port), 0);
    }

    #[test]
    fn first_idle_observation_does_not_skip_debounce() {
        let mut debounce = Debouncer::<1>::default();
        let first = debounce.update(1, IDLE_SCAN_MS);
        assert_eq!(first.pressed, 0);
        assert!(first.active);
        let second = debounce.update(1, ACTIVE_SCAN_MS);
        assert_eq!(second.pressed, 1);
        assert_eq!(second.changed, 1);
    }

    #[test]
    fn bounce_resets_credit_and_release_is_debounced() {
        let mut debounce = Debouncer::<1>::default();
        debounce.update(1, 3);
        debounce.update(0, 3);
        assert_eq!(debounce.update(1, 3).pressed, 0);
        assert_eq!(debounce.update(1, 3).pressed, 1);
        assert_eq!(debounce.update(0, 10).pressed, 1);
        assert_eq!(debounce.update(0, 3).pressed, 0);
    }

    fn scan(hold: &mut PortHold, debounce: &mut Debouncer<1>, read: Option<u16>, ms: u16) -> u128 {
        let mut words = [u16::MAX; EXPANDER_COUNT];
        words[0] = read.unwrap_or(u16::MAX);
        let readable = if read.is_some() { u8::MAX } else { 0 };
        let raw = decode_pressed(Half::Left, hold.merge(words, readable, ms)) & 1;
        debounce.update(u128::from(raw), ms).pressed
    }

    #[test]
    fn short_read_failures_keep_a_held_key_without_a_second_press() {
        let (mut hold, mut debounce) = (PortHold::default(), Debouncer::<1>::default());
        let mut presses = 0;
        let mut last = 0;
        for read in [
            Some(0xfffe),
            Some(0xfffe),
            None,
            None,
            Some(0xfffe),
            Some(0xfffe),
        ] {
            let pressed = scan(&mut hold, &mut debounce, read, ACTIVE_SCAN_MS);
            presses += u8::from(pressed == 1 && last == 0);
            assert!(last == 0 || pressed == 1);
            last = pressed;
        }
        assert_eq!((presses, last), (1, 1));
    }

    #[test]
    fn partial_read_keeps_the_last_value_of_only_the_missing_port() {
        let mut hold = PortHold::default();
        hold.merge([0xfefe; EXPANDER_COUNT], u8::MAX, 3);
        let merged = hold.merge([0xffff; EXPANDER_COUNT], 0b10, 3);
        assert_eq!(merged[0], 0xfffe);
    }

    #[test]
    fn a_failing_bus_releases_held_keys_after_the_hold_window() {
        let (mut hold, mut debounce) = (PortHold::default(), Debouncer::<1>::default());
        scan(&mut hold, &mut debounce, Some(0xfffe), ACTIVE_SCAN_MS);
        assert_eq!(
            scan(&mut hold, &mut debounce, Some(0xfffe), ACTIVE_SCAN_MS),
            1
        );
        let mut elapsed = 0_u32;
        let mut streak = 0;
        let released_at = loop {
            streak += 1;
            let ms = failure_backoff_ms(streak);
            elapsed += u32::from(ms);
            if scan(&mut hold, &mut debounce, None, ms) == 0 {
                break elapsed;
            }
            assert!(elapsed < 1_000);
        };
        assert!(released_at > u32::from(PORT_HOLD_MS));
        assert_eq!(
            scan(&mut hold, &mut debounce, Some(0xfffe), ACTIVE_SCAN_MS),
            0
        );
        assert_eq!(
            scan(&mut hold, &mut debounce, Some(0xfffe), ACTIVE_SCAN_MS),
            1
        );
    }

    #[test]
    fn retry_backoff_caps_at_one_second() {
        assert_eq!(failure_backoff_ms(0), 10);
        assert_eq!(failure_backoff_ms(1), 20);
        assert_eq!(failure_backoff_ms(7), 1000);
        assert_eq!(failure_backoff_ms(u8::MAX), 1000);
    }

    #[test]
    fn half_snapshots_place_each_half_in_its_own_raw_range() {
        assert_eq!(half_snapshot(Half::Left, 0b101), 0b101);
        assert_eq!(
            half_snapshot(Half::Right, 0b101),
            0b101_u128 << LEFT_KEY_COUNT
        );
    }

    #[test]
    fn idle_safety_scan_is_much_slower_than_the_old_poll() {
        assert_eq!(IDLE_SAFETY_SCAN_MS, 250);
        assert!(IDLE_SAFETY_SCAN_MS >= IDLE_SCAN_MS * 20);
    }

    #[test]
    fn link_sleep_waits_on_the_key_interrupt_alone() {
        assert_eq!(idle_safety_scan_ms(false), Some(IDLE_SAFETY_SCAN_MS));
        assert_eq!(idle_safety_scan_ms(true), None);
    }
}

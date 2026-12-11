use crate::battery::UNKNOWN_PERCENT;
use crate::dongle_protocol::Role;

pub const FEATURE_REPORT_ID: u8 = 2;
pub const FEATURE_DATA_BYTES: usize = 4;
pub const FEATURE_REPORT_BYTES: usize = 1 + FEATURE_DATA_BYTES;
pub const FLAG_CONNECTED: u8 = 1;
pub const FLAG_CHARGING: u8 = 2;
pub const MESSAGE_BYTES: usize = 1;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Slot {
    pub percent: u8,
    pub flags: u8,
}

impl Slot {
    pub const NEVER: Slot = Slot {
        percent: UNKNOWN_PERCENT,
        flags: 0,
    };
}

pub const fn encode_message(percent: u8) -> [u8; MESSAGE_BYTES] {
    [percent]
}

pub fn decode_message(bytes: &[u8]) -> Option<u8> {
    match bytes {
        [percent] if *percent <= 100 || *percent == UNKNOWN_PERCENT => Some(*percent),
        _ => None,
    }
}

pub const fn feature_data(left: Slot, right: Slot) -> [u8; FEATURE_DATA_BYTES] {
    [left.percent, left.flags, right.percent, right.flags]
}

pub fn feature_report(data: [u8; FEATURE_DATA_BYTES]) -> [u8; FEATURE_REPORT_BYTES] {
    let mut report = [FEATURE_REPORT_ID; FEATURE_REPORT_BYTES];
    report[1..].copy_from_slice(&data);
    report
}

pub const fn half_feature_data(
    role: Role,
    percent: u8,
    usb_power: bool,
) -> [u8; FEATURE_DATA_BYTES] {
    let own = Slot {
        percent,
        flags: FLAG_CONNECTED | if usb_power { FLAG_CHARGING } else { 0 },
    };
    match role {
        Role::Left => feature_data(own, Slot::NEVER),
        Role::Right => feature_data(Slot::NEVER, own),
    }
}

pub const fn dongle_slot(percent: u8, connected: bool) -> Slot {
    Slot {
        percent,
        flags: if connected { FLAG_CONNECTED } else { 0 },
    }
}

#[cfg(target_arch = "arm")]
pub struct FeatureHandler(pub fn() -> [u8; FEATURE_DATA_BYTES]);

#[cfg(target_arch = "arm")]
impl embassy_usb::class::hid::RequestHandler for FeatureHandler {
    fn get_report(
        &mut self,
        id: embassy_usb::class::hid::ReportId,
        buf: &mut [u8],
    ) -> Option<usize> {
        if id != embassy_usb::class::hid::ReportId::Feature(FEATURE_REPORT_ID)
            || buf.len() < FEATURE_REPORT_BYTES
        {
            return None;
        }
        buf[..FEATURE_REPORT_BYTES].copy_from_slice(&feature_report((self.0)()));
        Some(FEATURE_REPORT_BYTES)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn message_roundtrips_valid_percent_and_rejects_the_rest() {
        for percent in (0..=100).chain([UNKNOWN_PERCENT]) {
            assert_eq!(decode_message(&encode_message(percent)), Some(percent));
        }
        assert_eq!(decode_message(&[101]), None);
        assert_eq!(decode_message(&[200]), None);
        assert_eq!(decode_message(&[]), None);
        assert_eq!(decode_message(&[50, 0]), None);
    }

    #[test]
    fn dongle_report_lists_left_then_right_with_flags() {
        let left = dongle_slot(80, true);
        let right = dongle_slot(UNKNOWN_PERCENT, false);
        assert_eq!(feature_data(left, right), [80, 1, 0xff, 0]);
        assert_eq!(
            feature_data(dongle_slot(55, false), dongle_slot(42, true)),
            [55, 0, 42, 1]
        );
        assert_eq!(feature_data(Slot::NEVER, Slot::NEVER), [0xff, 0, 0xff, 0]);
    }

    #[test]
    fn feature_report_starts_with_the_report_id() {
        assert_eq!(FEATURE_REPORT_ID, 2);
        assert_eq!(feature_report([1, 2, 3, 4]), [2, 1, 2, 3, 4]);
    }

    #[test]
    fn half_fills_only_its_own_slot() {
        assert_eq!(half_feature_data(Role::Left, 77, true), [77, 3, 0xff, 0]);
        assert_eq!(half_feature_data(Role::Right, 12, true), [0xff, 0, 12, 3]);
        assert_eq!(
            half_feature_data(Role::Left, 0xff, false),
            [0xff, 1, 0xff, 0]
        );
    }
}

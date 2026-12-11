use crate::report::{KEY_BITMAP_BYTES, KEYBOARD_REPORT_BYTES, KeyboardReport, ReportFrame};

pub const SERVICE_UUID_LE: [u8; 16] = 0xf3641500_00b0_4240_ba50_05ca45bf8abc_u128.to_le_bytes();
pub const UNIVERSAL_KEYBOARD_REPORT_BYTES: usize = 19;
pub const REPORT_BYTES: usize = 2 + UNIVERSAL_KEYBOARD_REPORT_BYTES + 2;
pub const ATT_MTU: u16 = REPORT_BYTES as u16 + 3;
pub const CONNECTION_INTERVAL_UNITS: u16 = 6;
pub const CONNECTION_LATENCY: u16 = 0;
pub const CONNECTION_TIMEOUT_UNITS: u16 = 400;
pub const ADVERTISING_INTERVAL_UNITS: u32 = 32;
pub const TX_POWER_DBM: i8 = 8;
pub const PAIR_FLAG: u8 = 1;
const MANUFACTURER_DATA: u8 = 0xff;
const COMPANY_ID: [u8; 2] = [0xff, 0xff];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Role {
    Left,
    Right,
}

impl Role {
    pub const ALL: [Role; 2] = [Role::Left, Role::Right];

    pub const fn index(self) -> usize {
        self as usize
    }

    const fn code(self) -> u8 {
        self as u8 + 1
    }

    const fn from_code(code: u8) -> Option<Self> {
        match code {
            1 => Some(Role::Left),
            2 => Some(Role::Right),
            _ => None,
        }
    }
}

pub const fn role_data(role: Role, pairing: bool) -> [u8; 4] {
    [
        COMPANY_ID[0],
        COMPANY_ID[1],
        role.code(),
        if pairing { PAIR_FLAG } else { 0 },
    ]
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Advertised {
    pub role: Role,
    pub pairing: bool,
}

pub fn parse_advertisement(mut data: &[u8]) -> Option<Advertised> {
    let mut has_service = false;
    let mut advertised = None;
    while let Some((&length, rest)) = data.split_first() {
        let length = length as usize;
        if length == 0 || rest.len() < length {
            break;
        }
        let value = &rest[1..length];
        match rest[0] {
            0x06 | 0x07 if value.as_chunks::<16>().0.contains(&SERVICE_UUID_LE) => {
                has_service = true;
            }
            MANUFACTURER_DATA if value.len() == 4 && value[..2] == COMPANY_ID => {
                advertised = Role::from_code(value[2]).map(|role| Advertised {
                    role,
                    pairing: value[3] & PAIR_FLAG != 0,
                });
            }
            _ => {}
        }
        data = &rest[length..];
    }
    advertised.filter(|_| has_service)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LinkAction {
    Ignore,
    Encrypt,
    Pair,
}

pub const fn link_action(bonded: bool, matches_bond: bool, pairing: bool) -> LinkAction {
    match (bonded && matches_bond, pairing) {
        (true, false) => LinkAction::Encrypt,
        (_, true) => LinkAction::Pair,
        (false, false) => LinkAction::Ignore,
    }
}

pub const fn half_accepts_bond(matches_bond: bool, pairing: bool) -> bool {
    pairing || matches_bond
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DongleReport {
    pub sequence: u16,
    pub frame: ReportFrame,
}

impl DongleReport {
    pub fn encode(self) -> [u8; REPORT_BYTES] {
        let mut bytes = [0; REPORT_BYTES];
        bytes[..2].copy_from_slice(&self.sequence.to_le_bytes());
        bytes[2..2 + KEYBOARD_REPORT_BYTES].copy_from_slice(self.frame.keyboard.as_bytes());
        bytes[2 + UNIVERSAL_KEYBOARD_REPORT_BYTES..]
            .copy_from_slice(&self.frame.consumer.to_le_bytes());
        bytes
    }

    pub fn decode(bytes: [u8; REPORT_BYTES]) -> Self {
        Self {
            sequence: u16::from_le_bytes(bytes[..2].try_into().unwrap()),
            frame: ReportFrame {
                keyboard: KeyboardReport {
                    modifiers: bytes[2],
                    reserved: bytes[3],
                    keys: bytes[4..4 + KEY_BITMAP_BYTES].try_into().unwrap(),
                },
                consumer: u16::from_le_bytes(
                    bytes[2 + UNIVERSAL_KEYBOARD_REPORT_BYTES..]
                        .try_into()
                        .unwrap(),
                ),
                pointer: Default::default(),
            },
        }
    }
}

pub struct DongleReportReceiver {
    last_sequence: Option<u16>,
}

impl DongleReportReceiver {
    pub const fn new() -> Self {
        Self {
            last_sequence: None,
        }
    }

    pub fn accept(&mut self, bytes: [u8; REPORT_BYTES]) -> Option<ReportFrame> {
        let report = DongleReport::decode(bytes);
        let current = report.sequence;
        if self.last_sequence.is_some_and(|last| {
            let distance = current.wrapping_sub(last);
            distance == 0 || distance >= 0x8000
        }) {
            return None;
        }
        self.last_sequence = Some(current);
        Some(report.frame)
    }
}

impl Default for DongleReportReceiver {
    fn default() -> Self {
        Self::new()
    }
}

pub struct RoleFrames {
    frames: [ReportFrame; 2],
    latest_consumer: Role,
}

impl RoleFrames {
    pub const fn new() -> Self {
        Self {
            frames: [ReportFrame::EMPTY; 2],
            latest_consumer: Role::Left,
        }
    }

    pub fn set(&mut self, role: Role, frame: ReportFrame) {
        if frame.consumer != 0 && frame.consumer != self.frames[role.index()].consumer {
            self.latest_consumer = role;
        }
        self.frames[role.index()] = frame;
    }

    pub fn clear(&mut self, role: Role) {
        self.frames[role.index()] = ReportFrame::EMPTY;
    }

    pub fn merged(&self) -> ReportFrame {
        let mut merged = ReportFrame::EMPTY;
        for frame in &self.frames {
            merged.keyboard.modifiers |= frame.keyboard.modifiers;
            for (out, key) in merged.keyboard.keys.iter_mut().zip(frame.keyboard.keys) {
                *out |= key;
            }
        }
        let latest = self.frames[self.latest_consumer.index()].consumer;
        let other = self.frames[1 - self.latest_consumer.index()].consumer;
        merged.consumer = if latest != 0 { latest } else { other };
        merged
    }
}

impl Default for RoleFrames {
    fn default() -> Self {
        Self::new()
    }
}

pub fn advertisement_has_dongle_service(mut data: &[u8]) -> bool {
    while let Some((&length, rest)) = data.split_first() {
        let length = length as usize;
        if length == 0 || rest.len() < length {
            return false;
        }
        let data_type = rest[0];
        let value = &rest[1..length];
        if matches!(data_type, 0x06 | 0x07) && value.as_chunks::<16>().0.contains(&SERVICE_UUID_LE)
        {
            return true;
        }
        data = &rest[length..];
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(modifiers: u8, key: u8, consumer: u16) -> ReportFrame {
        let mut keys = [0; KEY_BITMAP_BYTES];
        keys[0] = key;
        ReportFrame {
            keyboard: KeyboardReport {
                modifiers,
                reserved: 0,
                keys,
            },
            consumer,
            pointer: Default::default(),
        }
    }

    fn advertisement(role: Role, pairing: bool) -> [u8; 27] {
        let mut data = [0_u8; 27];
        data[..3].copy_from_slice(&[2, 0x01, 0x06]);
        data[3] = 17;
        data[4] = 0x07;
        data[5..21].copy_from_slice(&SERVICE_UUID_LE);
        data[21] = 5;
        data[22] = MANUFACTURER_DATA;
        data[23..].copy_from_slice(&role_data(role, pairing));
        data
    }

    #[test]
    fn report_round_trips_every_hid_field() {
        let report = DongleReport {
            sequence: 0x1234,
            frame: frame(5, 9, 0x02a0),
        };
        assert_eq!(DongleReport::decode(report.encode()), report);
        assert_eq!(REPORT_BYTES, UNIVERSAL_KEYBOARD_REPORT_BYTES + 4);
        assert!(
            report.encode()[2 + KEYBOARD_REPORT_BYTES..2 + UNIVERSAL_KEYBOARD_REPORT_BYTES]
                .iter()
                .all(|byte| *byte == 0)
        );
        assert!(ATT_MTU <= 64);
    }

    #[test]
    fn receiver_rejects_duplicates_and_old_frames_but_accepts_wrap() {
        let mut receiver = DongleReportReceiver::new();
        let encoded = |sequence| {
            DongleReport {
                sequence,
                frame: frame(0, sequence as u8, 0),
            }
            .encode()
        };
        assert!(receiver.accept(encoded(0xfffe)).is_some());
        assert!(receiver.accept(encoded(0xfffe)).is_none());
        assert!(receiver.accept(encoded(0xfffd)).is_none());
        assert!(receiver.accept(encoded(0xffff)).is_some());
        assert!(receiver.accept(encoded(0)).is_some());
    }

    #[test]
    fn advertisement_requires_the_complete_dongle_uuid() {
        let mut data = advertisement(Role::Left, false);
        assert!(advertisement_has_dongle_service(&data));
        data[20] ^= 1;
        assert!(!advertisement_has_dongle_service(&data));
        assert_eq!(parse_advertisement(&data), None);
        assert!(!advertisement_has_dongle_service(&[17, 0x07, 1]));
    }

    #[test]
    fn advertisement_carries_the_role_and_pairing_mode() {
        for role in Role::ALL {
            for pairing in [false, true] {
                assert_eq!(
                    parse_advertisement(&advertisement(role, pairing)),
                    Some(Advertised { role, pairing })
                );
            }
        }
        assert_eq!(role_data(Role::Left, false), [0xff, 0xff, 1, 0]);
        assert_eq!(role_data(Role::Right, true), [0xff, 0xff, 2, 1]);
    }

    #[test]
    fn advertisement_without_a_valid_role_is_rejected() {
        let mut data = advertisement(Role::Left, false);
        data[25] = 0;
        assert_eq!(parse_advertisement(&data), None);
        data[25] = 3;
        assert_eq!(parse_advertisement(&data), None);
        let mut data = advertisement(Role::Right, false);
        data[23] = 0x12;
        assert_eq!(parse_advertisement(&data), None);
        assert_eq!(
            parse_advertisement(&advertisement(Role::Left, false)[..21]),
            None
        );
    }

    #[test]
    fn bond_is_replaced_only_when_the_half_advertises_pairing_mode() {
        assert_eq!(link_action(true, true, false), LinkAction::Encrypt);
        assert_eq!(link_action(true, false, false), LinkAction::Ignore);
        assert_eq!(link_action(false, false, false), LinkAction::Ignore);
        assert_eq!(link_action(true, true, true), LinkAction::Pair);
        assert_eq!(link_action(true, false, true), LinkAction::Pair);
        assert_eq!(link_action(false, false, true), LinkAction::Pair);
    }

    #[test]
    fn half_accepts_a_new_dongle_only_while_pairing() {
        assert!(half_accepts_bond(true, false));
        assert!(!half_accepts_bond(false, false));
        assert!(half_accepts_bond(false, true));
    }

    #[test]
    fn merged_report_ors_modifiers_and_key_bitmaps() {
        let mut frames = RoleFrames::new();
        frames.set(Role::Left, frame(0b01, 0b0001, 0));
        frames.set(Role::Right, frame(0b10, 0b0100, 0));
        let merged = frames.merged();
        assert_eq!(merged.keyboard.modifiers, 0b11);
        assert_eq!(merged.keyboard.keys[0], 0b0101);
        assert_eq!(merged.consumer, 0);
    }

    #[test]
    fn disconnect_clears_only_that_roles_frame() {
        let mut frames = RoleFrames::new();
        frames.set(Role::Left, frame(1, 1, 0x00e9));
        frames.set(Role::Right, frame(2, 4, 0));
        frames.clear(Role::Left);
        let merged = frames.merged();
        assert_eq!(merged.keyboard.modifiers, 2);
        assert_eq!(merged.keyboard.keys[0], 4);
        assert_eq!(merged.consumer, 0);
        frames.clear(Role::Right);
        assert_eq!(frames.merged(), ReportFrame::EMPTY);
    }

    #[test]
    fn consumer_is_the_most_recent_non_zero_usage() {
        let mut frames = RoleFrames::new();
        frames.set(Role::Left, frame(0, 0, 0x00e9));
        assert_eq!(frames.merged().consumer, 0x00e9);
        frames.set(Role::Right, frame(0, 0, 0x00cd));
        assert_eq!(frames.merged().consumer, 0x00cd);
        frames.set(Role::Right, frame(0, 0, 0));
        assert_eq!(frames.merged().consumer, 0x00e9);
        frames.set(Role::Left, frame(0, 0, 0));
        assert_eq!(frames.merged().consumer, 0);
        frames.set(Role::Right, frame(0, 0, 0x00ea));
        frames.set(Role::Left, frame(0, 0, 0x00b5));
        assert_eq!(frames.merged().consumer, 0x00b5);
        frames.clear(Role::Left);
        assert_eq!(frames.merged().consumer, 0x00ea);
    }
}

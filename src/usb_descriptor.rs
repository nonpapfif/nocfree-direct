use crate::report::{KEY_BITMAP_BITS, LAST_BITMAP_USAGE};

pub use crate::report::KEYBOARD_REPORT_BYTES;
pub use crate::report::POINTER_REPORT_BYTES;
pub const CONSUMER_REPORT_BYTES: usize = 2;
pub const CONSUMER_POINTER_REPORT_BYTES: usize = 1 + POINTER_REPORT_BYTES;
pub const USB_CONSUMER_REPORT_ID: u8 = 1;
pub const USB_POINTER_REPORT_ID: u8 = 2;

macro_rules! keyboard_report_descriptor {
    ($($padding:expr),* $(,)?) => { &[
    0x05, 0x01, // Usage Page (Generic Desktop)
    0x09, 0x06, // Usage (Keyboard)
    0xa1, 0x01, // Collection (Application)
    0x05, 0x07, // Usage Page (Keyboard)
    0x19, 0xe0, // Usage Minimum (Left Control)
    0x29, 0xe7, // Usage Maximum (Right GUI)
    0x15, 0x00, // Logical Minimum (0)
    0x25, 0x01, // Logical Maximum (1)
    0x75, 0x01, // Report Size (1)
    0x95, 0x08, // Report Count (8)
    0x81, 0x02, // Input (Data, Variable, Absolute)
    0x75, 0x08, // Report Size (8)
    0x95, 0x01, // Report Count (1)
    0x81, 0x01, // Input (Constant)
    0x05, 0x08, // Usage Page (LEDs)
    0x19, 0x01, // Usage Minimum (Num Lock)
    0x29, 0x05, // Usage Maximum (Kana)
    0x75, 0x01, // Report Size (1)
    0x95, 0x05, // Report Count (5)
    0x91, 0x02, // Output (Data, Variable, Absolute)
    0x75, 0x03, // Report Size (3)
    0x95, 0x01, // Report Count (1)
    0x91, 0x01, // Output (Constant)
    0x05, 0x07, // Usage Page (Keyboard)
    0x19, 0x04, // Usage Minimum (A)
    0x29, LAST_BITMAP_USAGE, // Usage Maximum
    0x15, 0x00, // Logical Minimum (0)
    0x25, 0x01, // Logical Maximum (1)
    0x75, 0x01, // Report Size (1)
    0x95, KEY_BITMAP_BITS, // Report Count
    0x81, 0x02, // Input (Data, Variable, Absolute)
    $($padding,)*
    0xc0, // End Collection
    ] };
}

#[cfg(feature = "layout-jis")]
#[rustfmt::skip]
pub const KEYBOARD_REPORT_DESCRIPTOR: &[u8] = keyboard_report_descriptor!(
    0x75, 0x01, // Report Size (1)
    0x95, 0x01, // Report Count (1)
    0x81, 0x01, // Input (Constant, Array, Absolute)
);

#[cfg(not(feature = "layout-jis"))]
pub const KEYBOARD_REPORT_DESCRIPTOR: &[u8] = keyboard_report_descriptor!();

pub const CONSUMER_REPORT_DESCRIPTOR: &[u8] = &[
    0x05, 0x0c, // Usage Page (Consumer)
    0x09, 0x01, // Usage (Consumer Control)
    0xa1, 0x01, // Collection (Application)
    0x15, 0x00, // Logical Minimum (0)
    0x26, 0xff, 0x03, // Logical Maximum (0x03ff)
    0x19, 0x00, // Usage Minimum (0)
    0x2a, 0xff, 0x03, // Usage Maximum (0x03ff)
    0x75, 0x10, // Report Size (16)
    0x95, 0x01, // Report Count (1)
    0x81, 0x00, // Input (Data, Array, Absolute)
    0xc0, // End Collection
];

pub const CONSUMER_POINTER_REPORT_DESCRIPTOR: &[u8] = &[
    0x05,
    0x0c, // Usage Page (Consumer)
    0x09,
    0x01, // Usage (Consumer Control)
    0xa1,
    0x01, // Collection (Application)
    0x85,
    USB_CONSUMER_REPORT_ID, // Report ID (Consumer)
    0x15,
    0x00, // Logical Minimum (0)
    0x26,
    0xff,
    0x03, // Logical Maximum (1023)
    0x19,
    0x00, // Usage Minimum (0)
    0x2a,
    0xff,
    0x03, // Usage Maximum (1023)
    0x75,
    0x10, // Report Size (16)
    0x95,
    0x01, // Report Count (1)
    0x81,
    0x00, // Input (Data, Array, Absolute)
    0xc0, // End Collection
    0x05,
    0x01, // Usage Page (Generic Desktop)
    0x09,
    0x02, // Usage (Mouse)
    0xa1,
    0x01, // Collection (Application)
    0x85,
    USB_POINTER_REPORT_ID, // Report ID (Pointer)
    0x09,
    0x01, // Usage (Pointer)
    0xa1,
    0x00, // Collection (Physical)
    0x05,
    0x09, // Usage Page (Button)
    0x19,
    0x01, // Usage Minimum (Button 1)
    0x29,
    0x03, // Usage Maximum (Button 3)
    0x15,
    0x00, // Logical Minimum (0)
    0x25,
    0x01, // Logical Maximum (1)
    0x95,
    0x03, // Report Count (3)
    0x75,
    0x01, // Report Size (1)
    0x81,
    0x02, // Input (Data, Variable, Absolute)
    0x95,
    0x05, // Report Count (5)
    0x75,
    0x01, // Report Size (1)
    0x81,
    0x01, // Input (Constant)
    0x05,
    0x01, // Usage Page (Generic Desktop)
    0x09,
    0x30, // Usage (X)
    0x09,
    0x31, // Usage (Y)
    0x09,
    0x38, // Usage (Wheel)
    0x15,
    0x81, // Logical Minimum (-127)
    0x25,
    0x7f, // Logical Maximum (127)
    0x75,
    0x08, // Report Size (8)
    0x95,
    0x03, // Report Count (3)
    0x81,
    0x06, // Input (Data, Variable, Relative)
    0xc0, // End Collection (Physical)
    0xc0, // End Collection (Application)
];

pub const VENDOR_USAGE_PAGE: u16 = 0xff60;
pub const VENDOR_USAGE: u8 = 0x62;

pub const VENDOR_REPORT_DESCRIPTOR: &[u8] = &[
    0x06, 0x60, 0xff, // Usage Page (Vendor 0xFF60)
    0x09, 0x62, // Usage (0x62)
    0xa1, 0x01, // Collection (Application)
    0x85, 0x02, // Report ID (2)
    0x09, 0x63, // Usage (0x63)
    0x15, 0x00, // Logical Minimum (0)
    0x26, 0xff, 0x00, // Logical Maximum (255)
    0x75, 0x08, // Report Size (8)
    0x95, 0x04, // Report Count (4)
    0xb1, 0x02, // Feature (Data, Variable, Absolute)
    0xc0, // End Collection
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vendor_descriptor_declares_one_four_byte_feature_report() {
        use crate::battery_report::{FEATURE_DATA_BYTES, FEATURE_REPORT_ID};
        assert!(VENDOR_REPORT_DESCRIPTOR.starts_with(&[0x06, 0x60, 0xff, 0x09, VENDOR_USAGE]));
        assert_eq!(VENDOR_USAGE_PAGE, 0xff60);
        assert!(
            VENDOR_REPORT_DESCRIPTOR
                .windows(2)
                .any(|b| b == [0x85, FEATURE_REPORT_ID])
        );
        assert!(
            VENDOR_REPORT_DESCRIPTOR
                .windows(4)
                .any(|b| b == [0x75, 0x08, 0x95, FEATURE_DATA_BYTES as u8])
        );
        assert_eq!(
            VENDOR_REPORT_DESCRIPTOR
                .iter()
                .filter(|b| **b == 0xb1)
                .count(),
            1
        );
        assert!(VENDOR_REPORT_DESCRIPTOR.ends_with(&[0xb1, 0x02, 0xc0]));
        assert!(
            !VENDOR_REPORT_DESCRIPTOR
                .windows(2)
                .any(|b| b == [0x81, 0x02])
        );
    }

    #[test]
    fn report_sizes_match_the_descriptors() {
        #[cfg(feature = "layout-jis")]
        {
            assert_eq!(KEYBOARD_REPORT_BYTES, 19);
            assert!(
                KEYBOARD_REPORT_DESCRIPTOR
                    .windows(6)
                    .any(|bytes| bytes == [0x75, 0x01, 0x95, 0x01, 0x81, 0x01])
            );
        }
        #[cfg(not(feature = "layout-jis"))]
        assert_eq!(KEYBOARD_REPORT_BYTES, 16);
        assert!(
            KEYBOARD_REPORT_DESCRIPTOR
                .windows(2)
                .any(|bytes| { bytes == [0x29, LAST_BITMAP_USAGE] })
        );
        assert!(
            KEYBOARD_REPORT_DESCRIPTOR
                .windows(2)
                .any(|bytes| { bytes == [0x95, KEY_BITMAP_BITS] })
        );
        assert_eq!(CONSUMER_REPORT_BYTES, 2);
        assert_eq!(CONSUMER_POINTER_REPORT_BYTES, 5);
        assert_eq!(POINTER_REPORT_BYTES, 4);
        assert!(KEYBOARD_REPORT_DESCRIPTOR.ends_with(&[0xc0]));
        assert!(CONSUMER_REPORT_DESCRIPTOR.ends_with(&[0xc0]));
        assert!(
            CONSUMER_POINTER_REPORT_DESCRIPTOR
                .windows(2)
                .any(|bytes| bytes == [0x85, USB_CONSUMER_REPORT_ID])
        );
        assert!(
            CONSUMER_POINTER_REPORT_DESCRIPTOR
                .windows(2)
                .any(|bytes| bytes == [0x85, USB_POINTER_REPORT_ID])
        );
        assert!(
            CONSUMER_POINTER_REPORT_DESCRIPTOR
                .windows(2)
                .any(|bytes| bytes == [0x09, 0x02])
        );
    }
}

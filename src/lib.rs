#![cfg_attr(not(test), no_std)]

pub mod advertising;
pub mod battery;
pub mod battery_report;
pub mod bond_record;
#[cfg(target_arch = "arm")]
pub mod bond_store;
#[cfg(target_arch = "arm")]
pub mod dongle_ble;
pub mod dongle_protocol;
#[cfg(target_arch = "arm")]
pub mod half;
#[cfg(target_arch = "arm")]
pub mod hardware_scanner;
pub mod keymap;
pub mod output_policy;
#[cfg(target_arch = "arm")]
pub mod output_router;
pub mod pca9555;
#[cfg(target_arch = "arm")]
pub mod platform;
pub mod power_policy;
pub mod report;
pub mod scanner;
pub mod status_led;
pub mod usb_descriptor;

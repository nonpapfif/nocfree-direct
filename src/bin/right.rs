#![no_main]
#![no_std]

use embassy_nrf::bind_interrupts;
use embassy_nrf::peripherals::{TWISPI0, USBD};
use embassy_nrf::saadc;
use embassy_nrf::twim;
use embassy_nrf::usb;
use nocfree_and_rust::half;
use nocfree_and_rust::scanner::Half;

bind_interrupts!(struct Irqs {
    USBD => usb::InterruptHandler<USBD>;
    TWISPI0 => twim::InterruptHandler<TWISPI0>;
    SAADC => saadc::InterruptHandler;
});

#[embassy_executor::main]
async fn main(_spawner: embassy_executor::Spawner) {
    half::run(Half::Right, Irqs).await;
}

use core::cell::{Cell, RefCell};

use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::{Channel, TrySendError};

use crate::output_policy::{Output, OutputSwitch};
pub use crate::report::ReportFrame;

pub const USB_QUEUE_FRAMES: usize = 16;
pub const BLE_QUEUE_FRAMES: usize = 64;

type Queue<const N: usize> = Channel<CriticalSectionRawMutex, ReportFrame, N>;

pub struct OutputRouter {
    latest: Mutex<CriticalSectionRawMutex, Cell<ReportFrame>>,
    switch: Mutex<CriticalSectionRawMutex, RefCell<OutputSwitch>>,
    usb_queue: Queue<USB_QUEUE_FRAMES>,
    ble_queue: Queue<BLE_QUEUE_FRAMES>,
}

impl OutputRouter {
    pub const fn new() -> Self {
        Self {
            latest: Mutex::new(Cell::new(ReportFrame::EMPTY)),
            switch: Mutex::new(RefCell::new(OutputSwitch::new(false))),
            usb_queue: Channel::new(),
            ble_queue: Channel::new(),
        }
    }

    pub fn publish(&self, frame: ReportFrame) {
        self.latest.lock(|latest| latest.set(frame));
        self.send_transient(frame);
    }

    pub fn republish(&self) {
        self.publish(self.latest.lock(Cell::get));
    }

    pub fn send_transient(&self, frame: ReportFrame) {
        enqueue_latest(&self.usb_queue, frame);
        enqueue_latest(&self.ble_queue, frame);
    }

    pub fn set_vbus(&self, vbus: bool) {
        if self
            .switch
            .lock(|switch| switch.borrow_mut().set_vbus(vbus))
        {
            self.usb_queue.clear();
            self.ble_queue.clear();
            self.republish();
        }
    }

    pub fn output(&self) -> Output {
        self.switch.lock(|switch| switch.borrow().output())
    }

    pub fn take_release(&self, output: Output) -> bool {
        self.switch
            .lock(|switch| switch.borrow_mut().take_release(output))
    }

    pub async fn wait_usb(&self) -> ReportFrame {
        self.usb_queue.receive().await
    }

    pub async fn wait_ble(&self) -> ReportFrame {
        self.ble_queue.receive().await
    }

    pub fn synchronize_usb(&self) {
        self.usb_queue.clear();
        enqueue_latest(&self.usb_queue, self.latest.lock(Cell::get));
    }

    pub fn synchronize_ble(&self) {
        self.ble_queue.clear();
        enqueue_latest(&self.ble_queue, self.latest.lock(Cell::get));
    }
}

impl Default for OutputRouter {
    fn default() -> Self {
        Self::new()
    }
}

fn enqueue_latest<const N: usize>(queue: &Queue<N>, frame: ReportFrame) {
    let mut pending = frame;
    loop {
        match queue.try_send(pending) {
            Ok(()) => break,
            Err(TrySendError::Full(frame)) => {
                pending = frame;
                let _ = queue.try_receive();
            }
        }
    }
}

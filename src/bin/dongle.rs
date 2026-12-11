#![no_main]
#![no_std]

use core::cell::RefCell;
use core::slice;
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use embassy_futures::join::{join, join3, join5};
use embassy_nrf::bind_interrupts;
use embassy_nrf::interrupt::{self, InterruptExt, Priority};
use embassy_nrf::peripherals::USBD;
use embassy_nrf::usb::vbus_detect::SoftwareVbusDetect;
use embassy_nrf::usb::{self, Driver};
use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::{Channel, TrySendError};
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Instant, Timer};
use embassy_usb::class::cdc_acm::{CdcAcmClass, State as CdcState};
use embassy_usb::class::hid::{Config as HidConfig, HidWriter, State as HidState};
use embassy_usb::driver::Driver as UsbDriver;
use embassy_usb::{Builder, Config};
use nocfree_and_rust::battery::UNKNOWN_PERCENT;
use nocfree_and_rust::battery_report::{FeatureHandler, decode_message, dongle_slot, feature_data};
use nocfree_and_rust::bond_store::{BondStore, SlotSecurity, run_storage};
use nocfree_and_rust::dongle_ble::{DongleClient, DongleClientEvent};
use nocfree_and_rust::dongle_protocol::{
    ATT_MTU, CONNECT_TIMEOUT_UNITS, CONNECTION_INTERVAL_UNITS, CONNECTION_LATENCY,
    CONNECTION_TIMEOUT_UNITS, DongleReportReceiver, LinkAction, Role, RoleFrames,
    parse_advertisement, wanted_link,
};
use nocfree_and_rust::output_router::ReportFrame;
use nocfree_and_rust::platform::{
    DONGLE_LINKS, enable_usb_power_events, reboot_application, reboot_to_bootloader,
    softdevice_config, update_usb_power,
};
use nocfree_and_rust::usb_descriptor::{
    CONSUMER_REPORT_BYTES, CONSUMER_REPORT_DESCRIPTOR, KEYBOARD_REPORT_BYTES,
    KEYBOARD_REPORT_DESCRIPTOR, VENDOR_REPORT_DESCRIPTOR,
};
use nrf_softdevice::ble::{
    Address, AuthenticateError, Connection, EncryptError, SecurityMode, central, gatt_client,
};
use nrf_softdevice::{RawError, Softdevice};
use static_cell::StaticCell;

bind_interrupts!(struct Irqs {
    USBD => usb::InterruptHandler<USBD>;
});

type Link = Signal<CriticalSectionRawMutex, Connection>;

static BONDS: BondStore<2> = BondStore::new();
static OPEN: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];
static SECURITY: [SlotSecurity<2>; 2] = [
    SlotSecurity::new(&BONDS, 0, &OPEN[0]),
    SlotSecurity::new(&BONDS, 1, &OPEN[1]),
];
static BUSY: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];
static LINKS: [Link; 2] = [Signal::new(), Signal::new()];
static BATTERY: [AtomicU8; 2] = [
    AtomicU8::new(UNKNOWN_PERCENT),
    AtomicU8::new(UNKNOWN_PERCENT),
];
static CONNECTED: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];
static ROLE_FREE: Signal<CriticalSectionRawMutex, ()> = Signal::new();
static FRAMES: Mutex<CriticalSectionRawMutex, RefCell<RoleFrames>> =
    Mutex::new(RefCell::new(RoleFrames::new()));
static REPORTS: Channel<CriticalSectionRawMutex, ReportFrame, 16> = Channel::new();

fn enqueue_report(frame: ReportFrame) {
    let mut pending = frame;
    loop {
        match REPORTS.try_send(pending) {
            Ok(()) => return,
            Err(TrySendError::Full(frame)) => {
                pending = frame;
                let _ = REPORTS.try_receive();
            }
        }
    }
}

fn usb_feature_data() -> [u8; 4] {
    let slot = |index: usize| {
        dongle_slot(
            BATTERY[index].load(Ordering::Acquire),
            CONNECTED[index].load(Ordering::Acquire),
        )
    };
    feature_data(slot(0), slot(1))
}

fn now_ms() -> u64 {
    Instant::now().as_millis()
}

fn update_frames(change: impl FnOnce(&mut RoleFrames)) {
    enqueue_report(FRAMES.lock(|frames| {
        let mut frames = frames.borrow_mut();
        change(&mut frames);
        frames.merged()
    }));
}

async fn run_expiry() -> ! {
    loop {
        Timer::after(Duration::from_millis(100)).await;
        let merged = FRAMES.lock(|frames| {
            let mut frames = frames.borrow_mut();
            frames.expire(now_ms()).then(|| frames.merged())
        });
        if let Some(merged) = merged {
            enqueue_report(merged);
        }
    }
}

async fn run_usb_reports<'d, D: UsbDriver<'d>>(
    mut keyboard: HidWriter<'d, D, KEYBOARD_REPORT_BYTES>,
    mut consumer: HidWriter<'d, D, CONSUMER_REPORT_BYTES>,
) -> ! {
    loop {
        join(keyboard.ready(), consumer.ready()).await;
        REPORTS.clear();
        update_frames(|_| {});
        loop {
            let frame = REPORTS.receive().await;
            if keyboard.write(frame.keyboard.as_bytes()).await.is_err()
                || consumer.write(&frame.consumer.to_le_bytes()).await.is_err()
            {
                break;
            }
        }
    }
}

async fn wait_for_security(connection: &Connection) -> bool {
    for _ in 0..1_500 {
        if connection.handle().is_none() {
            return false;
        }
        if matches!(
            connection.security_mode(),
            SecurityMode::JustWorks
                | SecurityMode::Mitm
                | SecurityMode::LescMitm
                | SecurityMode::Signed
                | SecurityMode::SignedMitm
        ) {
            return true;
        }
        Timer::after(Duration::from_millis(20)).await;
    }
    false
}

fn in_progress(error: &RawError) -> bool {
    matches!(error, RawError::InvalidState | RawError::Busy)
}

async fn secure_connection(connection: &Connection) -> bool {
    match connection.encrypt() {
        Ok(()) => {}
        Err(EncryptError::PeerKeysNotFound) => match connection.request_pairing() {
            Ok(()) => {}
            Err(AuthenticateError::Raw(error)) if in_progress(&error) => {}
            Err(_) => return false,
        },
        Err(EncryptError::Raw(error)) if in_progress(&error) => {}
        Err(_) => return false,
    }
    wait_for_security(connection).await
}

async fn disconnect(connection: &Connection) {
    let _ = connection.disconnect();
    while connection.handle().is_some() {
        Timer::after(Duration::from_millis(5)).await;
    }
}

async fn run_link(connection: &Connection, role: Role) {
    if !secure_connection(connection).await {
        return;
    }
    let Ok(client) = gatt_client::discover::<DongleClient>(connection).await else {
        return;
    };
    if client.report_cccd_write(true).await.is_err() {
        return;
    }
    if client.battery_cccd_write(true).await.is_err() {
        return;
    }
    update_frames(|frames| frames.clear(role));
    CONNECTED[role.index()].store(true, Ordering::Release);
    let mut receiver = DongleReportReceiver::new();
    let _ = gatt_client::run(connection, &client, |event| match event {
        DongleClientEvent::ReportNotification(bytes) => {
            if let Some(frame) = receiver.accept(bytes) {
                update_frames(|frames| frames.set(role, frame, now_ms()));
            }
        }
        DongleClientEvent::BatteryNotification(bytes) => {
            if let Some(percent) = decode_message(&bytes) {
                BATTERY[role.index()].store(percent, Ordering::Release);
            }
        }
    })
    .await;
}

async fn run_role(role: Role) -> ! {
    loop {
        let connection = LINKS[role.index()].wait().await;
        run_link(&connection, role).await;
        CONNECTED[role.index()].store(false, Ordering::Release);
        update_frames(|frames| frames.clear(role));
        disconnect(&connection).await;
        OPEN[role.index()].store(false, Ordering::Release);
        BUSY[role.index()].store(false, Ordering::Release);
        ROLE_FREE.signal(());
    }
}

fn candidate(
    report: &nrf_softdevice::raw::ble_gap_evt_adv_report_t,
) -> Option<(Role, LinkAction, Address)> {
    if report.type_.connectable() == 0 || report.data.len == 0 {
        return None;
    }
    let data = unsafe { slice::from_raw_parts(report.data.p_data, report.data.len as usize) };
    let advertised = parse_advertisement(data)?;
    let index = advertised.role.index();
    let address = Address::from_raw(report.peer_addr);
    let action = wanted_link(
        [
            BUSY[0].load(Ordering::Acquire),
            BUSY[1].load(Ordering::Acquire),
        ],
        advertised,
        BONDS.has_peer(index),
        BONDS.matches(index, address),
    )?;
    Some((advertised.role, action, address))
}

async fn run_scanner(softdevice: &Softdevice) -> ! {
    BONDS.wait_ready().await;
    loop {
        if BUSY.iter().all(|busy| busy.load(Ordering::Acquire)) {
            ROLE_FREE.wait().await;
            continue;
        }
        let mut scan_config = central::ScanConfig::default();
        scan_config.window = scan_config.interval;
        scan_config.timeout = CONNECT_TIMEOUT_UNITS;
        let Ok((role, action, address)) = central::scan(softdevice, &scan_config, candidate).await
        else {
            Timer::after(Duration::from_millis(10)).await;
            continue;
        };
        let index = role.index();
        BUSY[index].store(true, Ordering::Release);
        OPEN[index].store(action == LinkAction::Pair, Ordering::Release);
        if action == LinkAction::Pair {
            BONDS.clear(index);
        }

        let addresses = [&address];
        let mut config = central::ConnectConfig {
            att_mtu: Some(ATT_MTU),
            ..Default::default()
        };
        config.scan_config.whitelist = Some(&addresses);
        config.scan_config.timeout = CONNECT_TIMEOUT_UNITS;
        config.conn_params.min_conn_interval = CONNECTION_INTERVAL_UNITS;
        config.conn_params.max_conn_interval = CONNECTION_INTERVAL_UNITS;
        config.conn_params.slave_latency = CONNECTION_LATENCY;
        config.conn_params.conn_sup_timeout = CONNECTION_TIMEOUT_UNITS;
        match central::connect_with_security(softdevice, &config, &SECURITY[index]).await {
            Ok(connection) => LINKS[index].signal(connection),
            Err(_) => {
                OPEN[index].store(false, Ordering::Release);
                BUSY[index].store(false, Ordering::Release);
            }
        }
    }
}

async fn cdc_control<'d, D: UsbDriver<'d>>(mut cdc: CdcAcmClass<'d, D>) -> ! {
    cdc.wait_connection().await;
    let (_sender, receiver, _control) = cdc.split_with_control();
    loop {
        match receiver.line_coding().data_rate() {
            1200 => {
                Timer::after(Duration::from_millis(100)).await;
                if receiver.line_coding().data_rate() == 1200 {
                    reboot_to_bootloader();
                }
            }
            2400 => {
                for role in Role::ALL {
                    BONDS.clear(role.index());
                }
                Timer::after(Duration::from_millis(500)).await;
                reboot_application();
            }
            _ => Timer::after(Duration::from_millis(20)).await,
        }
    }
}

#[embassy_executor::main]
async fn main(_spawner: embassy_executor::Spawner) {
    let mut nrf_config = embassy_nrf::config::Config::default();
    nrf_config.gpiote_interrupt_priority = Priority::P2;
    nrf_config.time_interrupt_priority = Priority::P2;
    let peripherals = embassy_nrf::init(nrf_config);
    interrupt::USBD.set_priority(Priority::P2);

    let softdevice = Softdevice::enable(&softdevice_config(b"NocFree Direct Dongle", DONGLE_LINKS));
    let flash = nrf_softdevice::Flash::take(softdevice);
    let (usb_detected, power_ready) = enable_usb_power_events();
    static VBUS: StaticCell<SoftwareVbusDetect> = StaticCell::new();
    let vbus = VBUS.init(SoftwareVbusDetect::new(usb_detected, power_ready));

    let usb_driver = Driver::new(peripherals.USBD, Irqs, &*vbus);
    let mut usb_config = Config::new(0x239a, 0x80d8);
    usb_config.manufacturer = Some("NocFree");
    usb_config.product = Some("NocFree Direct Dongle");
    usb_config.serial_number = Some("RUST-DONGLE");
    usb_config.device_release = 0x0101;
    let mut config_descriptor = [0; 256];
    let mut bos_descriptor = [0; 64];
    let mut msos_descriptor = [0; 0];
    let mut control_buf = [0; 128];
    let mut keyboard_state = HidState::new();
    let mut consumer_state = HidState::new();
    let mut cdc_state = CdcState::new();
    let mut vendor_state = HidState::new();
    let mut vendor_handler = FeatureHandler(usb_feature_data);
    let mut usb_builder = Builder::new(
        usb_driver,
        usb_config,
        &mut config_descriptor,
        &mut bos_descriptor,
        &mut msos_descriptor,
        &mut control_buf,
    );
    let keyboard = HidWriter::<_, KEYBOARD_REPORT_BYTES>::new(
        &mut usb_builder,
        &mut keyboard_state,
        HidConfig {
            report_descriptor: KEYBOARD_REPORT_DESCRIPTOR,
            request_handler: None,
            poll_ms: 1,
            max_packet_size: KEYBOARD_REPORT_BYTES as u16,
        },
    );
    let consumer = HidWriter::<_, CONSUMER_REPORT_BYTES>::new(
        &mut usb_builder,
        &mut consumer_state,
        HidConfig {
            report_descriptor: CONSUMER_REPORT_DESCRIPTOR,
            request_handler: None,
            poll_ms: 1,
            max_packet_size: CONSUMER_REPORT_BYTES as u16,
        },
    );
    let cdc = CdcAcmClass::new(&mut usb_builder, &mut cdc_state, 64);
    let _vendor = HidWriter::<_, 8>::new(
        &mut usb_builder,
        &mut vendor_state,
        HidConfig {
            report_descriptor: VENDOR_REPORT_DESCRIPTOR,
            request_handler: Some(&mut vendor_handler),
            poll_ms: 255,
            max_packet_size: 8,
        },
    );
    let mut usb_device = usb_builder.build();

    join(
        softdevice.run_with_callback(|event| update_usb_power(vbus, event)),
        join(
            join5(
                usb_device.run(),
                cdc_control(cdc),
                run_usb_reports(keyboard, consumer),
                run_scanner(softdevice),
                join3(run_role(Role::Left), run_role(Role::Right), run_expiry()),
            ),
            run_storage(flash, &BONDS),
        ),
    )
    .await;
}

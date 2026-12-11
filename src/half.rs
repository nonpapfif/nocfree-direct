use core::cell::RefCell;
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use embassy_futures::join::{join, join3, join5};
use embassy_futures::select::{Either, Either3, select, select3};
use embassy_nrf::gpio::{Flex, Input, Level, Output, OutputDrive, Pull};
use embassy_nrf::interrupt::typelevel::Binding;
use embassy_nrf::interrupt::{self, InterruptExt, Priority};
use embassy_nrf::peripherals::{TWISPI0, USBD};
use embassy_nrf::pwm::SimplePwm;
use embassy_nrf::saadc::{self, Saadc};
use embassy_nrf::twim::{self, Twim};
use embassy_nrf::usb::vbus_detect::SoftwareVbusDetect;
use embassy_nrf::usb::{self, Driver};
use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Instant, Timer, with_timeout};
use embassy_usb::class::cdc_acm::{CdcAcmClass, State as CdcState};
use embassy_usb::class::hid::{Config as HidConfig, HidWriter, State as HidState};
use embassy_usb::driver::Driver as UsbDriver;
use embassy_usb::{Builder, Config};
use nrf_softdevice::ble::advertisement_builder::{
    AdvertisementDataType, Flag, LegacyAdvertisementBuilder, LegacyAdvertisementPayload,
    ServiceList,
};
use nrf_softdevice::ble::gatt_server::NotifyValueError;
use nrf_softdevice::ble::{SecurityMode, TxPower, gatt_server, peripheral};
use nrf_softdevice::{RawError, Softdevice, raw};
use static_cell::StaticCell;

use crate::backlight::{AUTO_OFF_SECS, BACKLIGHT_PWM_HZ, BacklightCommand, BacklightState};
use crate::battery::{
    SampleDeadline, VoltageFilter, millivolts_from_sample, percent_from_millivolts,
};
use crate::bond_store::{BondStore, SlotSecurity, run_storage};
use crate::dongle_ble::{DongleServer, DongleServerEvent};
use crate::dongle_protocol::{
    ADVERTISING_INTERVAL_UNITS, DongleReport, Role, SERVICE_UUID_LE, TX_POWER_DBM,
    half_accepts_bond, role_data,
};
use crate::hardware_scanner::{self, KeyState};
use crate::output_policy::Output as OutputKind;
use crate::output_router::{OutputRouter, ReportFrame};
use crate::pca9555::Pca9555Bus;
use crate::platform::{
    HALF_LINKS, USB_POWER_EVENT, cdc_recovery, enable_usb_power_events, key_wake_ready,
    reboot_application, reboot_to_bootloader, softdevice_config, try_system_off, update_usb_power,
    usb_power_detected,
};
use crate::power_policy::{DEEP_SLEEP_PREP_MS, DEEP_SLEEP_SECS, should_system_off};
use crate::report::{Command, ReportEngine, usage_report};
use crate::scanner::{Half, half_snapshot};
use crate::status_led::{UNKNOWN_BATTERY_PERCENT, low_battery_led_on, pairing_led_on};
use crate::usb_descriptor::{
    CONSUMER_POINTER_REPORT_BYTES, CONSUMER_POINTER_REPORT_DESCRIPTOR, KEYBOARD_REPORT_BYTES,
    KEYBOARD_REPORT_DESCRIPTOR, USB_CONSUMER_REPORT_ID, USB_POINTER_REPORT_ID,
};

const NOTIFICATION_RETRIES: u8 = 40;
const SECURITY_POLLS: u32 = 250;
const PAIRING_SECURITY_POLLS: u32 = 1_500;
const MAINTENANCE_MS: u64 = 20;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BleEvent {
    OutputChanged,
    Pair,
}

static KEYS: KeyState<32> = KeyState::new();
static OUTPUT: OutputRouter = OutputRouter::new();
static OUTPUT_CHANGED: Signal<CriticalSectionRawMutex, ()> = Signal::new();
static PAIR_REQUEST: Signal<CriticalSectionRawMutex, ()> = Signal::new();
static BONDS: BondStore<1> = BondStore::new();
static PAIRING: AtomicBool = AtomicBool::new(false);
static SECURITY: SlotSecurity<1> = SlotSecurity::new(&BONDS, 0, &PAIRING);
static BACKLIGHT_STATE: Mutex<CriticalSectionRawMutex, RefCell<BacklightState>> =
    Mutex::new(RefCell::new(BacklightState::new()));
static BACKLIGHT_CONTROL: Signal<CriticalSectionRawMutex, BacklightState> = Signal::new();
static BACKLIGHT_ACTIVITY: Signal<CriticalSectionRawMutex, ()> = Signal::new();
static POWER_ACTIVITY: Signal<CriticalSectionRawMutex, ()> = Signal::new();
static KEY_TAP: Signal<CriticalSectionRawMutex, u8> = Signal::new();
static BATTERY_LEVEL: AtomicU8 = AtomicU8::new(UNKNOWN_BATTERY_PERCENT);

const fn advertisement(role: Role, pairing: bool) -> LegacyAdvertisementPayload {
    LegacyAdvertisementBuilder::new()
        .flags(&[Flag::GeneralDiscovery, Flag::LE_Only])
        .services_128(ServiceList::Complete, &[SERVICE_UUID_LE])
        .raw(
            AdvertisementDataType::MANUFACTURER_SPECIFIC_DATA,
            &role_data(role, pairing),
        )
        .build()
}

static ADVERTISEMENTS: [[LegacyAdvertisementPayload; 2]; 2] = [
    [
        advertisement(Role::Left, false),
        advertisement(Role::Left, true),
    ],
    [
        advertisement(Role::Right, false),
        advertisement(Role::Right, true),
    ],
];
static SCAN_RESPONSES: [LegacyAdvertisementPayload; 2] = [
    LegacyAdvertisementBuilder::new()
        .full_name("NocFree Direct Left")
        .build(),
    LegacyAdvertisementBuilder::new()
        .full_name("NocFree Direct Right")
        .build(),
];

fn set_backlight(command: BacklightCommand) {
    let state = BACKLIGHT_STATE.lock(|state| {
        let mut state = state.borrow_mut();
        state.apply(command);
        *state
    });
    BACKLIGHT_CONTROL.signal(state);
}

fn apply_snapshot(engine: &mut ReportEngine, half: Half, pressed: u64) {
    let effects =
        engine.apply_snapshot_at(half_snapshot(half, pressed), Instant::now().as_millis());
    for command in effects.commands() {
        match *command {
            Command::Reset => reboot_application(),
            Command::Boot => reboot_to_bootloader(),
            Command::Pair => PAIR_REQUEST.signal(()),
            Command::BacklightToggle => set_backlight(BacklightCommand::Toggle),
            Command::BacklightDown => set_backlight(BacklightCommand::Down),
            Command::BacklightUp => set_backlight(BacklightCommand::Up),
            Command::KeyTap(key) => KEY_TAP.signal(key),
            Command::None => {}
        }
    }
    if effects.keyboard_changed || effects.consumer_changed || effects.pointer_changed {
        OUTPUT.publish(ReportFrame {
            keyboard: effects.keyboard,
            consumer: effects.consumer,
            pointer: effects.pointer,
        });
    }
}

async fn process_keys(half: Half) -> ! {
    let mut engine = ReportEngine::default();
    let mut pressed = 0;
    loop {
        if pressed == 0 {
            let value = KEYS.wait_changed().await;
            if value != 0 {
                BACKLIGHT_ACTIVITY.signal(());
                POWER_ACTIVITY.signal(());
            }
            pressed = value;
        } else if let Either::First(value) = select(
            KEYS.wait_changed(),
            Timer::after(Duration::from_millis(MAINTENANCE_MS)),
        )
        .await
        {
            if value & !pressed != 0 {
                BACKLIGHT_ACTIVITY.signal(());
                POWER_ACTIVITY.signal(());
            }
            pressed = value;
        }
        apply_snapshot(&mut engine, half, pressed);
    }
}

async fn run_output_select() -> ! {
    loop {
        USB_POWER_EVENT.wait().await;
        OUTPUT.set_vbus(usb_power_detected());
        OUTPUT_CHANGED.signal(());
    }
}

async fn run_usb_reports<'d, D: UsbDriver<'d>>(
    mut keyboard: HidWriter<'d, D, KEYBOARD_REPORT_BYTES>,
    mut consumer: HidWriter<'d, D, CONSUMER_POINTER_REPORT_BYTES>,
) -> ! {
    loop {
        join(keyboard.ready(), consumer.ready()).await;
        OUTPUT.synchronize_usb();
        loop {
            let frame = OUTPUT.wait_usb().await;
            if OUTPUT.take_release(OutputKind::Usb)
                && write_usb(&mut keyboard, &mut consumer, ReportFrame::EMPTY)
                    .await
                    .is_err()
            {
                break;
            }
            if OUTPUT.output() == OutputKind::Usb
                && write_usb(&mut keyboard, &mut consumer, frame)
                    .await
                    .is_err()
            {
                break;
            }
        }
    }
}

async fn write_usb<'d, D: UsbDriver<'d>>(
    keyboard: &mut HidWriter<'d, D, KEYBOARD_REPORT_BYTES>,
    consumer: &mut HidWriter<'d, D, CONSUMER_POINTER_REPORT_BYTES>,
    frame: ReportFrame,
) -> Result<(), embassy_usb::driver::EndpointError> {
    keyboard.write(frame.keyboard.as_bytes()).await?;
    consumer
        .write(&[
            USB_CONSUMER_REPORT_ID,
            frame.consumer as u8,
            (frame.consumer >> 8) as u8,
        ])
        .await?;
    consumer
        .write(&[
            USB_POINTER_REPORT_ID,
            frame.pointer.buttons,
            frame.pointer.x as u8,
            frame.pointer.y as u8,
            frame.pointer.wheel as u8,
        ])
        .await
}

async fn send_notification(mut send: impl FnMut() -> Result<(), NotifyValueError>) -> bool {
    for _ in 0..NOTIFICATION_RETRIES {
        match send() {
            Ok(()) => return true,
            Err(NotifyValueError::Raw(RawError::Resources | RawError::Busy)) => {
                Timer::after(Duration::from_millis(5)).await;
            }
            Err(_) => return false,
        }
    }
    false
}

async fn notify_reports(connection: &nrf_softdevice::ble::Connection, server: &DongleServer) {
    let mut sequence = 0_u16;
    OUTPUT.synchronize_ble();
    loop {
        let frame = OUTPUT.wait_ble().await;
        if OUTPUT.take_release(OutputKind::Ble) {
            let report = DongleReport {
                sequence,
                frame: ReportFrame::EMPTY,
            }
            .encode();
            sequence = sequence.wrapping_add(1);
            if !send_notification(|| server.dongle.notify_report(connection, &report)).await {
                return;
            }
        }
        if OUTPUT.output() != OutputKind::Ble {
            continue;
        }
        let report = DongleReport { sequence, frame }.encode();
        sequence = sequence.wrapping_add(1);
        if !send_notification(|| server.dongle.notify_report(connection, &report)).await {
            return;
        }
    }
}

async fn wait_any_event() -> BleEvent {
    match select(OUTPUT_CHANGED.wait(), PAIR_REQUEST.wait()).await {
        Either::First(()) => BleEvent::OutputChanged,
        Either::Second(()) => BleEvent::Pair,
    }
}

async fn wait_link_event() -> BleEvent {
    loop {
        match wait_any_event().await {
            BleEvent::OutputChanged if OUTPUT.output() == OutputKind::Ble => {}
            event => return event,
        }
    }
}

fn apply_event(event: BleEvent) {
    if event == BleEvent::Pair {
        BONDS.clear(0);
        PAIRING.store(true, Ordering::Release);
    }
}

fn set_connection_tx_power(connection: &nrf_softdevice::ble::Connection) {
    let handle = connection.handle().expect("connected handle");
    assert_eq!(
        unsafe {
            raw::sd_ble_gap_tx_power_set(
                raw::BLE_GAP_TX_POWER_ROLES_BLE_GAP_TX_POWER_ROLE_CONN as u8,
                handle,
                TX_POWER_DBM,
            )
        },
        raw::NRF_SUCCESS
    );
}

async fn disconnect(connection: &nrf_softdevice::ble::Connection) {
    let _ = connection.disconnect();
    while connection.handle().is_some() {
        Timer::after(Duration::from_millis(5)).await;
    }
}

async fn wait_for_security(
    connection: &nrf_softdevice::ble::Connection,
    server: &DongleServer,
) -> Result<bool, BleEvent> {
    let polls = if PAIRING.load(Ordering::Acquire) {
        PAIRING_SECURITY_POLLS
    } else {
        SECURITY_POLLS
    };
    let security = async {
        for _ in 0..polls {
            if connection.handle().is_none() {
                return Ok(false);
            }
            if matches!(
                connection.security_mode(),
                SecurityMode::JustWorks
                    | SecurityMode::Mitm
                    | SecurityMode::LescMitm
                    | SecurityMode::Signed
                    | SecurityMode::SignedMitm
            ) {
                return Ok(true);
            }
            if let Either::Second(event) =
                select(Timer::after(Duration::from_millis(20)), wait_link_event()).await
            {
                return Err(event);
            }
        }
        Ok(false)
    };
    match select(gatt_server::run(connection, server, |_| {}), security).await {
        Either::First(_) => Ok(false),
        Either::Second(result) => result,
    }
}

async fn run_ble(softdevice: &Softdevice, server: &DongleServer, role: Role) -> ! {
    BONDS.wait_ready().await;
    PAIRING.store(!BONDS.has_peer(0), Ordering::Release);
    loop {
        if OUTPUT.output() != OutputKind::Ble {
            apply_event(wait_any_event().await);
            continue;
        }
        let advertising_config = peripheral::Config {
            interval: ADVERTISING_INTERVAL_UNITS,
            tx_power: TxPower::Plus8dBm,
            ..Default::default()
        };
        let advertising = peripheral::advertise_pairable(
            softdevice,
            peripheral::ConnectableAdvertisement::ScannableUndirected {
                adv_data: &ADVERTISEMENTS[role.index()][PAIRING.load(Ordering::Acquire) as usize],
                scan_data: &SCAN_RESPONSES[role.index()],
            },
            &advertising_config,
            &SECURITY,
        );
        let connection = match select(advertising, wait_any_event()).await {
            Either::First(Ok(connection)) => connection,
            Either::First(Err(_)) => {
                Timer::after(Duration::from_millis(100)).await;
                continue;
            }
            Either::Second(event) => {
                apply_event(event);
                continue;
            }
        };
        set_connection_tx_power(&connection);
        let accepted = half_accepts_bond(
            BONDS.matches(0, connection.peer_address()),
            PAIRING.load(Ordering::Acquire),
        );
        let secured = if accepted && connection.request_security().is_ok() {
            wait_for_security(&connection, server).await
        } else {
            Ok(false)
        };
        let event = match secured {
            Ok(true) => match select3(
                gatt_server::run(&connection, server, |event| {
                    if event == DongleServerEvent::Subscribed {
                        OUTPUT.synchronize_ble();
                    }
                }),
                notify_reports(&connection, server),
                wait_link_event(),
            )
            .await
            {
                Either3::Third(event) => Some(event),
                _ => None,
            },
            Ok(false) => None,
            Err(event) => Some(event),
        };
        disconnect(&connection).await;
        if let Some(event) = event {
            apply_event(event);
        }
    }
}

async fn sample_battery(
    saadc: &mut Saadc<'_, 1>,
    enable: &mut Output<'_>,
    filter: &mut VoltageFilter,
) -> u8 {
    enable.set_high();
    Timer::after(Duration::from_millis(5)).await;
    let mut total = 0_i32;
    for _ in 0..8 {
        let mut sample = [0_i16; 1];
        saadc.sample(&mut sample).await;
        total += sample[0] as i32;
    }
    enable.set_low();
    let millivolts = millivolts_from_sample((total / 8) as i16);
    percent_from_millivolts(filter.update(millivolts))
}

async fn run_hardware(
    mut pwm: SimplePwm<'_>,
    mut battery_enable: Output<'_>,
    mut saadc: Saadc<'_, 1>,
) -> ! {
    pwm.set_period(BACKLIGHT_PWM_HZ);
    let mut backlight = BACKLIGHT_STATE.lock(|state| *state.borrow());
    pwm.set_duty(0, backlight.duty(pwm.max_duty()));
    saadc.calibrate().await;
    let mut filter = VoltageFilter::new();
    pwm.set_duty(0, pwm.max_duty());
    let initial = sample_battery(&mut saadc, &mut battery_enable, &mut filter).await;
    BATTERY_LEVEL.store(initial, Ordering::Release);
    pwm.set_duty(0, backlight.duty(pwm.max_duty()));
    let mut measurement = SampleDeadline::new(Instant::now().as_secs());
    loop {
        if measurement.due(Instant::now().as_secs()) {
            pwm.set_duty(0, pwm.max_duty());
            let level = sample_battery(&mut saadc, &mut battery_enable, &mut filter).await;
            BATTERY_LEVEL.store(level, Ordering::Release);
            pwm.set_duty(0, backlight.duty(pwm.max_duty()));
            measurement.completed(Instant::now().as_secs());
        }
        if let Either::First(state) = select(
            BACKLIGHT_CONTROL.wait(),
            Timer::at(Instant::from_secs(measurement.next())),
        )
        .await
        {
            backlight = state;
            pwm.set_duty(0, backlight.duty(pwm.max_duty()));
        }
    }
}

async fn run_status_leds(mut red: Flex<'_>, mut blue: Option<Output<'_>>) -> ! {
    red.set_high();
    red.set_as_input_output(Pull::None, OutputDrive::Standard0Disconnect1);
    let mut tick = 0_u32;
    loop {
        if low_battery_led_on(BATTERY_LEVEL.load(Ordering::Acquire), tick) {
            red.set_low();
        } else {
            red.set_high();
        }
        if let Some(blue) = blue.as_mut() {
            let pairing = PAIRING.load(Ordering::Acquire) && OUTPUT.output() == OutputKind::Ble;
            if pairing_led_on(pairing, tick) {
                blue.set_low();
            } else {
                blue.set_high();
            }
        }
        tick = tick.wrapping_add(1);
        Timer::after(Duration::from_millis(250)).await;
    }
}

async fn run_backlight_timeout() -> ! {
    loop {
        while with_timeout(
            Duration::from_secs(AUTO_OFF_SECS),
            BACKLIGHT_ACTIVITY.wait(),
        )
        .await
        .is_ok()
        {}
        set_backlight(BacklightCommand::Idle);
        BACKLIGHT_ACTIVITY.wait().await;
        set_backlight(BacklightCommand::Wake);
    }
}

fn may_sleep(wake_pin: usize) -> bool {
    should_system_off(
        usb_power_detected(),
        PAIRING.load(Ordering::Acquire),
        key_wake_ready(wake_pin),
    )
}

async fn run_deep_sleep(wake_pin: usize) -> ! {
    loop {
        while with_timeout(Duration::from_secs(DEEP_SLEEP_SECS), POWER_ACTIVITY.wait())
            .await
            .is_ok()
        {}
        loop {
            if may_sleep(wake_pin) {
                set_backlight(BacklightCommand::Idle);
                Timer::after(Duration::from_millis(DEEP_SLEEP_PREP_MS)).await;
                if POWER_ACTIVITY.try_take().is_some() {
                    break;
                }
                if may_sleep(wake_pin) {
                    try_system_off(wake_pin);
                }
            }
            if with_timeout(Duration::from_secs(1), POWER_ACTIVITY.wait())
                .await
                .is_ok()
            {
                break;
            }
        }
    }
}

async fn run_key_tap_output() -> ! {
    loop {
        OUTPUT.send_transient(ReportFrame {
            keyboard: usage_report(KEY_TAP.wait().await, 0),
            ..ReportFrame::EMPTY
        });
        Timer::after(Duration::from_millis(8)).await;
        OUTPUT.send_transient(ReportFrame::EMPTY);
        OUTPUT.republish();
    }
}

pub async fn run<I>(half: Half, irqs: I)
where
    I: Binding<interrupt::typelevel::USBD, usb::InterruptHandler<USBD>>
        + Binding<interrupt::typelevel::TWISPI0, twim::InterruptHandler<TWISPI0>>
        + Binding<interrupt::typelevel::SAADC, saadc::InterruptHandler>
        + Copy,
{
    let mut nrf_config = embassy_nrf::config::Config::default();
    nrf_config.gpiote_interrupt_priority = Priority::P2;
    nrf_config.time_interrupt_priority = Priority::P2;
    let peripherals = embassy_nrf::init(nrf_config);
    interrupt::USBD.set_priority(Priority::P2);
    interrupt::TWISPI0.set_priority(Priority::P3);
    interrupt::SAADC.set_priority(Priority::P3);

    let (role, device_name, product, serial, vendor_id, product_id) = match half {
        Half::Left => (
            Role::Left,
            b"NocFree Direct Left".as_slice(),
            "NocFree Direct Left",
            "RUST-LEFT",
            0x2886,
            0x8029,
        ),
        Half::Right => (
            Role::Right,
            b"NocFree Direct Right".as_slice(),
            "NocFree Direct Right",
            "RUST-RIGHT",
            0x1d50,
            0x615e,
        ),
    };
    let (key_interrupt, battery_enable, red_status, blue_status, wake_pin) = match half {
        Half::Left => (
            Input::new(peripherals.P0_31, Pull::Up),
            Output::new(peripherals.P0_05, Level::Low, OutputDrive::Standard),
            Flex::new(peripherals.P0_09),
            Some(Output::new(
                peripherals.P0_10,
                Level::High,
                OutputDrive::Standard,
            )),
            31,
        ),
        Half::Right => (
            Input::new(peripherals.P0_05, Pull::Up),
            Output::new(peripherals.P0_31, Level::Low, OutputDrive::Standard),
            Flex::new(peripherals.P0_17),
            None,
            5,
        ),
    };

    let softdevice = Softdevice::enable(&softdevice_config(device_name, HALF_LINKS));
    let server = DongleServer::new(softdevice).unwrap();
    let flash = nrf_softdevice::Flash::take(softdevice);
    let (usb_detected, power_ready) = enable_usb_power_events();
    static VBUS: StaticCell<SoftwareVbusDetect> = StaticCell::new();
    let vbus = VBUS.init(SoftwareVbusDetect::new(usb_detected, power_ready));
    OUTPUT.set_vbus(usb_power_detected());
    let backlight_pwm = SimplePwm::new_1ch(peripherals.PWM2, peripherals.P0_20);
    let battery_saadc = Saadc::new(
        peripherals.SAADC,
        irqs,
        saadc::Config::default(),
        [saadc::ChannelConfig::single_ended(peripherals.P0_04)],
    );

    let mut sda = peripherals.P0_11;
    let mut scl = peripherals.P1_09;
    hardware_scanner::recover_i2c_bus(sda.reborrow(), scl.reborrow()).await;
    let mut twim_buffer = [0_u8; 3];
    let twim = Twim::new(
        peripherals.TWISPI0,
        irqs,
        sda,
        scl,
        twim::Config::default(),
        &mut twim_buffer,
    );
    let expanders = Pca9555Bus::new(twim);

    let usb_driver = Driver::new(peripherals.USBD, irqs, &*vbus);
    let mut usb_config = Config::new(vendor_id, product_id);
    usb_config.manufacturer = Some("NocFree");
    usb_config.product = Some(product);
    usb_config.serial_number = Some(serial);
    usb_config.device_release = 0x0101;
    let mut config_descriptor = [0; 256];
    let mut bos_descriptor = [0; 64];
    let mut msos_descriptor = [0; 0];
    let mut control_buf = [0; 128];
    let mut keyboard_state = HidState::new();
    let mut consumer_state = HidState::new();
    let mut cdc_state = CdcState::new();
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
    let consumer = HidWriter::<_, CONSUMER_POINTER_REPORT_BYTES>::new(
        &mut usb_builder,
        &mut consumer_state,
        HidConfig {
            report_descriptor: CONSUMER_POINTER_REPORT_DESCRIPTOR,
            request_handler: None,
            poll_ms: 1,
            max_packet_size: CONSUMER_POINTER_REPORT_BYTES as u16,
        },
    );
    let cdc = CdcAcmClass::new(&mut usb_builder, &mut cdc_state, 64);
    let mut usb_device = usb_builder.build();

    join(
        softdevice.run_with_callback(|event| update_usb_power(vbus, event)),
        join3(
            join5(
                usb_device.run(),
                cdc_recovery(cdc),
                run_usb_reports(keyboard, consumer),
                hardware_scanner::run(half, expanders, key_interrupt, &KEYS),
                process_keys(half),
            ),
            join5(
                run_output_select(),
                run_ble(softdevice, &server, role),
                run_storage(flash, &BONDS),
                run_hardware(backlight_pwm, battery_enable, battery_saadc),
                run_status_leds(red_status, blue_status),
            ),
            join3(
                run_backlight_timeout(),
                run_deep_sleep(wake_pin),
                run_key_tap_output(),
            ),
        ),
    )
    .await;
}

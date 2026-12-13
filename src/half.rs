use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};

use embassy_futures::join::{join, join3, join5};
use embassy_futures::select::{Either, Either3, Either4, select, select3, select4};
use embassy_nrf::Peri;
use embassy_nrf::gpio::{Flex, Input, Level, Output, OutputDrive, Pull};
use embassy_nrf::interrupt::typelevel::Binding;
use embassy_nrf::interrupt::{self, InterruptExt, Priority};
use embassy_nrf::peripherals::{P0_04, SAADC, TWISPI0, USBD};
use embassy_nrf::saadc::{self, ChannelConfig, Saadc};
use embassy_nrf::twim::{self, Twim};
use embassy_nrf::usb::vbus_detect::SoftwareVbusDetect;
use embassy_nrf::usb::{self, Driver};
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

use crate::advertising::{self, Plan};
use crate::battery::{
    NOTIFY_MAX_MS, SAMPLE_SECS, UNKNOWN_PERCENT, VoltageFilter, millivolts_from_sample,
    percent_from_millivolts, should_notify,
};
use crate::battery_report::{FeatureHandler, encode_message, half_feature_data};
use crate::bond_store::{BondStore, SlotSecurity, run_storage};
use crate::dongle_ble::{DongleServer, DongleServerEvent};
use crate::dongle_protocol::{
    DongleReport, RESEND_MS, Role, SERVICE_UUID_LE, TX_POWER_DBM, frame_is_held, half_accepts_bond,
    role_data,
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
use crate::power_policy::{
    DEEP_SLEEP_PREP_MS, IdleTier, idle_tier, next_check_ms, replays_wake_frames, should_link_sleep,
    should_system_off,
};
use crate::report::{Command, ReportEngine};
use crate::scanner::{Half, half_snapshot};
use crate::status_led::{LED_TICK_MS, pairing_led_on};
use crate::usb_descriptor::{
    CONSUMER_POINTER_REPORT_BYTES, CONSUMER_POINTER_REPORT_DESCRIPTOR, KEYBOARD_REPORT_BYTES,
    KEYBOARD_REPORT_DESCRIPTOR, USB_CONSUMER_REPORT_ID, USB_POINTER_REPORT_ID,
    VENDOR_REPORT_DESCRIPTOR,
};

const NOTIFICATION_RETRIES: u8 = 40;
const SECURITY_POLLS: u32 = 250;
const PAIRING_SECURITY_POLLS: u32 = 1_500;
const MAINTENANCE_MS: u64 = 20;
const READY_TIMEOUT_MS: u64 = 1_000;
const READY_SETTLE_MS: u64 = 50;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BleEvent {
    OutputChanged,
    Pair,
    Restart,
    Sleep,
}

static KEYS: KeyState<32> = KeyState::new();
static OUTPUT: OutputRouter = OutputRouter::new();
static OUTPUT_CHANGED: Signal<CriticalSectionRawMutex, ()> = Signal::new();
static PAIR_REQUEST: Signal<CriticalSectionRawMutex, ()> = Signal::new();
static ADV_RESTART: Signal<CriticalSectionRawMutex, ()> = Signal::new();
static SUBSCRIBED: Signal<CriticalSectionRawMutex, ()> = Signal::new();
static BATTERY_SUBSCRIBED: Signal<CriticalSectionRawMutex, ()> = Signal::new();
static BATTERY_CHANGED: Signal<CriticalSectionRawMutex, ()> = Signal::new();
static SAMPLING: AtomicBool = AtomicBool::new(false);
static BATTERY: AtomicU8 = AtomicU8::new(UNKNOWN_PERCENT);
static OWN_ROLE: AtomicU8 = AtomicU8::new(0);
static ADV_EPOCH_MS: AtomicU32 = AtomicU32::new(0);
static BONDS: BondStore<1> = BondStore::new();
static PAIRING: AtomicBool = AtomicBool::new(false);
static SECURITY: SlotSecurity<1> = SlotSecurity::new(&BONDS, 0, &PAIRING);
static LINK_SLEEP: Signal<CriticalSectionRawMutex, ()> = Signal::new();
static LINK_ASLEEP: AtomicBool = AtomicBool::new(false);
static LINK_WOKE: Signal<CriticalSectionRawMutex, ()> = Signal::new();
static LAST_PRESS_MS: AtomicU32 = AtomicU32::new(0);
static WAKE_PENDING: AtomicBool = AtomicBool::new(false);
static WAKE_MS: AtomicU32 = AtomicU32::new(0);

fn now_ms32() -> u32 {
    Instant::now().as_millis() as u32
}

fn ms_since(epoch: &AtomicU32) -> u64 {
    u64::from(now_ms32().wrapping_sub(epoch.load(Ordering::Acquire)))
}

fn sleep_due() -> bool {
    idle_tier(ms_since(&LAST_PRESS_MS)) != IdleTier::Active
        && should_link_sleep(usb_power_detected(), pairing_window_open())
}

fn key_pressed() {
    LAST_PRESS_MS.store(now_ms32(), Ordering::Release);
    ADV_RESTART.signal(());
}

fn restart_advertising() {
    ADV_EPOCH_MS.store(now_ms32(), Ordering::Release);
}

fn advertising_elapsed_ms() -> u64 {
    ms_since(&ADV_EPOCH_MS)
}

fn pairing_window_open() -> bool {
    advertising::pairing_window_open(PAIRING.load(Ordering::Acquire), advertising_elapsed_ms())
}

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

fn apply_snapshot(engine: &mut ReportEngine, half: Half, pressed: u64) {
    let effects =
        engine.apply_snapshot_at(half_snapshot(half, pressed), Instant::now().as_millis());
    for command in effects.commands() {
        match *command {
            Command::Reset => reboot_application(),
            Command::Boot => reboot_to_bootloader(),
            Command::Pair => PAIR_REQUEST.signal(()),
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
                key_pressed();
            }
            pressed = value;
        } else if let Either::First(value) = select(
            KEYS.wait_changed(),
            Timer::after(Duration::from_millis(MAINTENANCE_MS)),
        )
        .await
        {
            if value & !pressed != 0 {
                key_pressed();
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

async fn send_report(
    connection: &nrf_softdevice::ble::Connection,
    server: &DongleServer,
    sequence: &mut u16,
    frame: ReportFrame,
) -> Result<bool, ()> {
    let report = DongleReport {
        sequence: *sequence,
        frame,
    }
    .encode();
    *sequence = sequence.wrapping_add(1);
    for _ in 0..NOTIFICATION_RETRIES {
        match server.dongle.notify_report(connection, &report) {
            Ok(()) => return Ok(true),
            Err(NotifyValueError::Disconnected) => return Err(()),
            Err(NotifyValueError::Raw(RawError::Resources | RawError::Busy)) => {
                Timer::after(Duration::from_millis(5)).await;
            }
            Err(NotifyValueError::Raw(_)) => return Ok(false),
        }
    }
    Ok(false)
}

async fn notify_reports(connection: &nrf_softdevice::ble::Connection, server: &DongleServer) {
    let mut sequence = 0_u16;
    let mut last = ReportFrame::EMPTY;
    let mut unsent = false;
    if !replays_wake_frames(
        WAKE_PENDING.swap(false, Ordering::AcqRel),
        ms_since(&WAKE_MS),
    ) {
        OUTPUT.synchronize_ble();
    }
    loop {
        let frame = match select(
            OUTPUT.wait_ble(),
            Timer::after(Duration::from_millis(RESEND_MS)),
        )
        .await
        {
            Either::First(frame) => frame,
            Either::Second(()) if unsent || frame_is_held(&last) => last,
            Either::Second(()) => continue,
        };
        if OUTPUT.take_release(OutputKind::Ble) {
            let Ok(sent) = send_report(connection, server, &mut sequence, ReportFrame::EMPTY).await
            else {
                return;
            };
            unsent = !sent;
        }
        if OUTPUT.output() != OutputKind::Ble {
            last = ReportFrame::EMPTY;
            continue;
        }
        last = frame;
        let Ok(sent) = send_report(connection, server, &mut sequence, frame).await else {
            return;
        };
        unsent = !sent;
    }
}

async fn notify_battery(connection: &nrf_softdevice::ble::Connection, server: &DongleServer) {
    let mut last = None;
    loop {
        let percent = BATTERY.load(Ordering::Acquire);
        let now = Instant::now().as_millis();
        if should_notify(last, percent, now) {
            let message = encode_message(percent);
            for _ in 0..NOTIFICATION_RETRIES {
                match server.dongle.notify_battery(connection, &message) {
                    Ok(()) => {
                        last = Some((percent, now));
                        break;
                    }
                    Err(NotifyValueError::Disconnected) => return,
                    Err(NotifyValueError::Raw(RawError::Resources | RawError::Busy)) => {
                        Timer::after(Duration::from_millis(5)).await;
                    }
                    Err(_) => break,
                }
            }
        }
        select(
            BATTERY_CHANGED.wait(),
            Timer::after(Duration::from_millis(NOTIFY_MAX_MS)),
        )
        .await;
    }
}

async fn sample_battery<I>(
    irqs: I,
    adc: &mut Peri<'_, SAADC>,
    pin: &mut Peri<'_, P0_04>,
    enable: &mut Output<'_>,
    filter: &mut VoltageFilter,
) -> u8
where
    I: Binding<interrupt::typelevel::SAADC, saadc::InterruptHandler>,
{
    SAMPLING.store(true, Ordering::Release);
    enable.set_high();
    let mut saadc = Saadc::new(
        adc.reborrow(),
        irqs,
        saadc::Config::default(),
        [ChannelConfig::single_ended(pin.reborrow())],
    );
    saadc.calibrate().await;
    Timer::after(Duration::from_millis(5)).await;
    let mut total = 0_i32;
    for _ in 0..8 {
        let mut sample = [0_i16; 1];
        saadc.sample(&mut sample).await;
        total += i32::from(sample[0]);
    }
    drop(saadc);
    enable.set_low();
    SAMPLING.store(false, Ordering::Release);
    percent_from_millivolts(filter.update(millivolts_from_sample((total / 8) as i16)))
}

async fn run_battery<I>(
    irqs: I,
    mut adc: Peri<'_, SAADC>,
    mut pin: Peri<'_, P0_04>,
    mut enable: Output<'_>,
) -> !
where
    I: Binding<interrupt::typelevel::SAADC, saadc::InterruptHandler> + Copy,
{
    let mut filter = VoltageFilter::new();
    loop {
        let percent = sample_battery(irqs, &mut adc, &mut pin, &mut enable, &mut filter).await;
        BATTERY.store(percent, Ordering::Release);
        BATTERY_CHANGED.signal(());
        Timer::after(Duration::from_secs(SAMPLE_SECS)).await;
    }
}

async fn serve_dongle(connection: &nrf_softdevice::ble::Connection, server: &DongleServer) {
    SUBSCRIBED.wait().await;
    let _ = with_timeout(
        Duration::from_millis(READY_TIMEOUT_MS),
        BATTERY_SUBSCRIBED.wait(),
    )
    .await;
    Timer::after(Duration::from_millis(READY_SETTLE_MS)).await;
    select(
        notify_reports(connection, server),
        notify_battery(connection, server),
    )
    .await;
}

fn usb_feature_data() -> [u8; 4] {
    let role = if OWN_ROLE.load(Ordering::Relaxed) == 0 {
        Role::Left
    } else {
        Role::Right
    };
    half_feature_data(role, BATTERY.load(Ordering::Acquire), usb_power_detected())
}

async fn wait_any_event() -> BleEvent {
    loop {
        let event = match select4(
            OUTPUT_CHANGED.wait(),
            PAIR_REQUEST.wait(),
            ADV_RESTART.wait(),
            LINK_SLEEP.wait(),
        )
        .await
        {
            Either4::First(()) => BleEvent::OutputChanged,
            Either4::Second(()) => BleEvent::Pair,
            Either4::Third(()) => BleEvent::Restart,
            Either4::Fourth(()) => BleEvent::Sleep,
        };
        if event != BleEvent::Sleep || sleep_due() {
            return event;
        }
    }
}

async fn wait_link_event() -> BleEvent {
    loop {
        match wait_any_event().await {
            BleEvent::OutputChanged if OUTPUT.output() == OutputKind::Ble => {}
            BleEvent::Restart => {}
            event => return event,
        }
    }
}

fn mark_wake() {
    WAKE_MS.store(now_ms32(), Ordering::Release);
    WAKE_PENDING.store(true, Ordering::Release);
}

fn apply_event(event: BleEvent) {
    match event {
        BleEvent::Sleep if sleep_due() => {
            LINK_ASLEEP.store(true, Ordering::Release);
            OUTPUT.synchronize_ble();
            return;
        }
        BleEvent::Sleep => mark_wake(),
        BleEvent::Pair => {
            BONDS.clear(0);
            PAIRING.store(true, Ordering::Release);
        }
        BleEvent::OutputChanged | BleEvent::Restart => {}
    }
    restart_advertising();
}

fn wake_link(event: BleEvent) {
    LINK_ASLEEP.store(false, Ordering::Release);
    LINK_WOKE.signal(());
    if event == BleEvent::Restart {
        OUTPUT.synchronize_ble();
        mark_wake();
    }
    apply_event(event);
}

fn on_server_event(event: DongleServerEvent) {
    match event {
        DongleServerEvent::Subscribed => SUBSCRIBED.signal(()),
        DongleServerEvent::BatterySubscribed => BATTERY_SUBSCRIBED.signal(()),
        DongleServerEvent::Other => {}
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
    match select(
        gatt_server::run(connection, server, on_server_event),
        security,
    )
    .await
    {
        Either::First(_) => Ok(false),
        Either::Second(result) => result,
    }
}

async fn run_ble(softdevice: &Softdevice, server: &DongleServer, role: Role) -> ! {
    BONDS.wait_ready().await;
    PAIRING.store(!BONDS.has_peer(0), Ordering::Release);
    restart_advertising();
    loop {
        if LINK_ASLEEP.load(Ordering::Acquire) {
            let event = wait_any_event().await;
            if event != BleEvent::Sleep {
                wake_link(event);
            }
            continue;
        }
        if OUTPUT.output() != OutputKind::Ble {
            apply_event(wait_any_event().await);
            continue;
        }
        let pairing = PAIRING.load(Ordering::Acquire);
        let Plan::Advertise {
            interval_units,
            remaining_ms,
        } = advertising::plan(advertising_elapsed_ms(), pairing)
        else {
            apply_event(wait_any_event().await);
            continue;
        };
        let advertising_config = peripheral::Config {
            interval: interval_units,
            timeout: remaining_ms.map(|ms| (ms / 10).clamp(1, u64::from(u16::MAX)) as u16),
            tx_power: TxPower::Plus8dBm,
            ..Default::default()
        };
        let advertising = peripheral::advertise_pairable(
            softdevice,
            peripheral::ConnectableAdvertisement::ScannableUndirected {
                adv_data: &ADVERTISEMENTS[role.index()][pairing as usize],
                scan_data: &SCAN_RESPONSES[role.index()],
            },
            &advertising_config,
            &SECURITY,
        );
        let connection = match select(advertising, wait_any_event()).await {
            Either::First(Ok(connection)) => connection,
            Either::First(Err(peripheral::AdvertiseError::Timeout)) => continue,
            Either::First(Err(_)) => {
                Timer::after(Duration::from_millis(100)).await;
                continue;
            }
            Either::Second(event) => {
                apply_event(event);
                continue;
            }
        };
        SUBSCRIBED.reset();
        BATTERY_SUBSCRIBED.reset();
        let _ = gatt_server::set_sys_attrs(&connection, None);
        set_connection_tx_power(&connection);
        let accepted = half_accepts_bond(
            BONDS.matches(0, connection.peer_address()),
            PAIRING.load(Ordering::Acquire),
        );
        let secured = if accepted {
            wait_for_security(&connection, server).await
        } else {
            Ok(false)
        };
        let event = match secured {
            Ok(true) => match select3(
                gatt_server::run(&connection, server, on_server_event),
                serve_dongle(&connection, server),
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
        if event != Some(BleEvent::Sleep) {
            ADV_RESTART.reset();
        }
        if let Some(event) = event {
            apply_event(event);
        } else if accepted {
            restart_advertising();
        }
    }
}

async fn run_status_leds(mut red: Flex<'_>, mut blue: Option<Output<'_>>) -> ! {
    red.set_high();
    red.set_as_input_output(Pull::None, OutputDrive::Standard0Disconnect1);
    let mut tick = 0_u32;
    loop {
        let pairing = pairing_window_open() && OUTPUT.output() == OutputKind::Ble;
        let on = pairing_led_on(pairing, tick);
        match blue.as_mut() {
            Some(blue) if on => blue.set_low(),
            Some(blue) => blue.set_high(),
            None if on => red.set_low(),
            None => red.set_high(),
        }
        if pairing {
            tick = tick.wrapping_add(1);
            Timer::after(Duration::from_millis(LED_TICK_MS)).await;
        } else {
            tick = 0;
            Timer::after(Duration::from_secs(1)).await;
        }
    }
}

fn may_sleep(wake_pin: usize) -> bool {
    should_system_off(
        usb_power_detected(),
        pairing_window_open(),
        key_wake_ready(wake_pin),
        SAMPLING.load(Ordering::Acquire),
    )
}

fn system_off_due(wake_pin: usize) -> bool {
    idle_tier(ms_since(&LAST_PRESS_MS)) == IdleTier::SystemOff && may_sleep(wake_pin)
}

async fn run_power_tiers(wake_pin: usize) -> ! {
    loop {
        let idle_ms = ms_since(&LAST_PRESS_MS);
        if !LINK_ASLEEP.load(Ordering::Acquire) && sleep_due() {
            LINK_SLEEP.signal(());
        }
        if system_off_due(wake_pin) {
            Timer::after(Duration::from_millis(DEEP_SLEEP_PREP_MS)).await;
            if system_off_due(wake_pin) {
                try_system_off(wake_pin);
            }
        }
        Timer::after(Duration::from_millis(next_check_ms(idle_ms))).await;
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

    OWN_ROLE.store(role.index() as u8, Ordering::Relaxed);
    let softdevice = Softdevice::enable(&softdevice_config(device_name, HALF_LINKS));
    let server = DongleServer::new(softdevice).unwrap();
    let flash = nrf_softdevice::Flash::take(softdevice);
    let (usb_detected, power_ready) = enable_usb_power_events();
    static VBUS: StaticCell<SoftwareVbusDetect> = StaticCell::new();
    let vbus = VBUS.init(SoftwareVbusDetect::new(usb_detected, power_ready));
    OUTPUT.set_vbus(usb_power_detected());
    let _backlight_off = Output::new(peripherals.P0_20, Level::Low, OutputDrive::Standard);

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
        join3(
            join5(
                usb_device.run(),
                cdc_recovery(cdc),
                run_usb_reports(keyboard, consumer),
                hardware_scanner::run(
                    half,
                    expanders,
                    key_interrupt,
                    &KEYS,
                    &LINK_ASLEEP,
                    &LINK_WOKE,
                ),
                process_keys(half),
            ),
            join5(
                run_output_select(),
                run_ble(softdevice, &server, role),
                run_storage(flash, &BONDS),
                run_status_leds(red_status, blue_status),
                run_power_tiers(wake_pin),
            ),
            run_battery(irqs, peripherals.SAADC, peripherals.P0_04, battery_enable),
        ),
    )
    .await;
}

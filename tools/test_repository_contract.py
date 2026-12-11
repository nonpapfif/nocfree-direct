import re
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
REMOVED_MODULES = (
    "backlight",
    "battery_ble",
    "battery_status",
    "battery_telemetry",
    "battery_tracking",
    "battery_usb",
    "ble_hid",
    "dongle_battery",
    "link_keymap",
    "link_protocol",
    "link_usb",
    "split_ble",
    "split_diagnostics",
    "split_protocol",
)


def read(relative: str) -> str:
    return (ROOT / relative).read_text(encoding="utf-8")


class RepositoryContractTests(unittest.TestCase):
    def test_binaries_are_left_right_and_dongle(self) -> None:
        cargo = read("Cargo.toml")
        self.assertEqual(
            re.findall(r'\[\[bin\]\]\nname = "(\w+)"', cargo), ["left", "right", "dongle"]
        )
        for name in ("left", "right", "dongle"):
            self.assertTrue((ROOT / "src" / "bin" / f"{name}.rs").is_file())
        self.assertFalse((ROOT / "src" / "bin" / "central.rs").exists())

    def test_removed_modules_are_gone_and_unreferenced(self) -> None:
        library = read("src/lib.rs")
        for module in REMOVED_MODULES:
            self.assertFalse((ROOT / "src" / f"{module}.rs").exists(), module)
            self.assertNotIn(f"mod {module};", library)
        for path in (ROOT / "src").rglob("*.rs"):
            text = path.read_text(encoding="utf-8")
            for module in REMOVED_MODULES:
                self.assertNotIn(f"crate::{module}", text, path.name)
                self.assertNotIn(f"nocfree_and_rust::{module}", text, path.name)

    def test_linker_and_storage_boundaries_preserve_factory_regions(self) -> None:
        memory = read("memory.x")
        records = read("src/bond_record.rs")
        self.assertIn("FLASH : ORIGIN = 0x00027000, LENGTH = 0x0003E000", memory)
        self.assertIn("RAM : ORIGIN = 0x20010000, LENGTH = 0x00010000", memory)
        self.assertIn("pub const STORAGE_START: u32 = 0x65000", records)
        self.assertIn("pub const STORAGE_END: u32 = 0x6d000", records)

    def test_dfu_uses_softdevice_system_calls(self) -> None:
        platform = read("src/platform.rs")
        cargo = read("Cargo.toml")
        self.assertIn("sd_power_gpregret_clr(0, 0xff)", platform)
        self.assertIn("sd_power_gpregret_set(0, 0x57)", platform)
        self.assertIn("#[panic_handler]", platform)
        self.assertNotIn("panic-halt", cargo)
        self.assertNotIn("pac::POWER", platform)

    def test_all_ble_links_are_pinned_to_1m(self) -> None:
        gap = read("vendor/nrf-softdevice/src/ble/gap.rs")
        self.assertIn("rx_phys: raw::BLE_GAP_PHY_1MBPS as u8", gap)
        self.assertIn("tx_phys: raw::BLE_GAP_PHY_1MBPS as u8", gap)

    def test_softdevice_link_counts_are_per_binary(self) -> None:
        platform = read("src/platform.rs")
        self.assertIn("conn_count: links.peripheral + links.central", platform)
        self.assertIn("event_length: links.event_length", platform)
        self.assertIn("periph_role_count: links.peripheral", platform)
        self.assertIn("central_role_count: links.central", platform)
        self.assertRegex(
            platform, r"HALF_LINKS: Links = Links \{\s+peripheral: 1,\s+central: 0,\s+event_length: 24,"
        )
        self.assertRegex(
            platform, r"DONGLE_LINKS: Links = Links \{\s+peripheral: 0,\s+central: 2,\s+event_length: 2,"
        )
        self.assertIn("softdevice_config(device_name, HALF_LINKS)", read("src/half.rs"))
        self.assertIn("DONGLE_LINKS", read("src/bin/dongle.rs"))

    def test_halves_share_one_runtime_and_enumerate_independently(self) -> None:
        half = read("src/half.rs")
        self.assertIn("half::run(Half::Left, Irqs)", read("src/bin/left.rs"))
        self.assertIn("half::run(Half::Right, Irqs)", read("src/bin/right.rs"))
        self.assertIn('"NocFree Direct Left"', half)
        self.assertIn('"NocFree Direct Right"', half)
        self.assertIn("Config::new(vendor_id, product_id)", half)
        self.assertIn("HidWriter", half)
        self.assertIn("CdcAcmClass", half)
        self.assertIn("cdc_recovery(cdc)", half)
        self.assertIn("OUTPUT.set_vbus(usb_power_detected())", half)

    def test_half_ble_keeps_power_latency_and_security(self) -> None:
        half = read("src/half.rs")
        protocol = read("src/dongle_protocol.rs")
        self.assertIn("tx_power: TxPower::Plus8dBm", half)
        self.assertIn("pub const TX_POWER_DBM: i8 = 8;", protocol)
        self.assertIn("sd_ble_gap_tx_power_set", half)
        self.assertIn("pub const CONNECTION_INTERVAL_UNITS: u16 = 6;", protocol)
        self.assertIn("pub const CONNECTION_LATENCY: u16 = 30;", protocol)
        self.assertNotIn("request_security", half)
        self.assertIn("set_sys_attrs(&connection, None)", half)
        self.assertIn("SUBSCRIBED.wait().await", half)
        self.assertIn("advertise_pairable", half)
        self.assertIn("role_data(role, pairing)", half)
        self.assertIn("PAIR_REQUEST", half)

    def test_dongle_runs_one_link_per_role_and_keeps_cdc_recovery(self) -> None:
        dongle = read("src/bin/dongle.rs")
        self.assertIn("BondStore<2>", dongle)
        self.assertIn("run_role(Role::Left)", dongle)
        self.assertIn("run_role(Role::Right)", dongle)
        self.assertIn("frames.clear(role)", dongle)
        self.assertIn("wanted_link(", dongle)
        self.assertIn("scan_config.window = scan_config.interval", dongle)
        self.assertIn("config.scan_config.timeout = CONNECT_TIMEOUT_UNITS", dongle)
        self.assertIn("run_expiry()", dongle)
        self.assertIn("data_rate() {\n            1200 =>", dongle)
        self.assertIn("reboot_to_bootloader()", dongle)
        self.assertIn("CdcAcmClass", dongle)
        self.assertIn("HidWriter", dongle)

    def test_battery_report_keeps_frames_and_adds_a_last_vendor_interface(self) -> None:
        half = read("src/half.rs")
        dongle = read("src/bin/dongle.rs")
        descriptor = read("src/usb_descriptor.rs")
        self.assertIn("BATTERY_SUBSCRIBED.wait().await", half)
        self.assertIn("single_ended(pin.reborrow())", half)
        self.assertIn("drop(saadc)", half)
        self.assertIn("battery_cccd_write(true)", dongle)
        self.assertIn("0x06, 0x60, 0xff", descriptor)
        for text in (half, dongle):
            self.assertLess(text.index("CdcAcmClass::new("), text.index("report_descriptor: VENDOR_REPORT_DESCRIPTOR"))

    def test_pairing_gestures_hold_for_five_seconds(self) -> None:
        report = read("src/report.rs")
        keymap = read("src/keymap.rs")
        self.assertIn("pub const PAIR_HOLD_MS: u64 = 5_000;", report)
        self.assertIn("Action::Key(0x2b) => Action::PairKey(0x2b)", keymap)
        self.assertIn("Action::Key(0x2a) => Action::PairKey(0x2a)", keymap)

    def test_firmware_uses_published_gpio_pins(self) -> None:
        half = read("src/half.rs")
        for pin in ("P0_11", "P1_09", "P0_20"):
            self.assertIn(f"peripherals.{pin}", half)
        self.assertIn("Output::new(peripherals.P0_20, Level::Low", half)
        self.assertIn("Input::new(peripherals.P0_31, Pull::Up)", half)
        self.assertIn("Output::new(peripherals.P0_05, Level::Low", half)
        self.assertIn("Flex::new(peripherals.P0_09)", half)
        self.assertIn("peripherals.P0_10", half)
        self.assertIn("Input::new(peripherals.P0_05, Pull::Up)", half)
        self.assertIn("Output::new(peripherals.P0_31, Level::Low", half)
        self.assertIn("Flex::new(peripherals.P0_17)", half)

    def test_scanner_retries_transient_expander_startup_failures(self) -> None:
        scanner = read("src/hardware_scanner.rs")
        self.assertIn("expanders.configure_and_verify().await.is_err()", scanner)
        self.assertIn("failure_backoff_ms(fail_streak)", scanner)
        self.assertIn("interrupt.wait_for_low()", scanner)
        self.assertIn("IDLE_SAFETY_SCAN_MS", scanner)
        self.assertNotIn("core::future::pending", scanner)

    def test_halves_recover_i2c_before_starting_twim(self) -> None:
        scanner = read("src/hardware_scanner.rs")
        self.assertIn("for _ in 0..9", scanner)
        self.assertIn("sda.set_high()", scanner)
        half = read("src/half.rs")
        self.assertLess(
            half.index("hardware_scanner::recover_i2c_bus("),
            half.index("let twim = Twim::new("),
        )

    def test_layout_variants_stay_explicit_and_separate(self) -> None:
        cargo = read("Cargo.toml")
        selector = read("src/keymap.rs")
        for layout in ("ansi", "iso", "jis", "kr"):
            self.assertIn(f"layout-{layout} = []", cargo)
            self.assertTrue((ROOT / "src" / "keymap" / f"{layout}.rs").is_file())
            self.assertIn(f"mod {layout};", selector)
        self.assertIn('default = ["layout-ansi"]', cargo)

    def test_build_script_writes_the_three_direct_artifacts(self) -> None:
        builder = read("tools/build_release.py")
        compile(builder, "tools/build_release.py", "exec")
        self.assertIn('ARM_TARGET = "thumbv7em-none-eabihf"', builder)
        self.assertIn('f"NocFreeDirect_{layout}_{half}.uf2"', builder)
        self.assertIn('"NocFreeDirect_Dongle.uf2"', builder)
        self.assertIn('("left", "Left"), ("right", "Right")', builder)
        self.assertIn('"--dongle"', builder)
        self.assertNotIn("central", builder)

    def test_readme_names_artifacts_and_relative_links_exist(self) -> None:
        readme = read("README.md")
        for name in (
            "NocFreeDirect_ANSI_Left.uf2",
            "NocFreeDirect_ANSI_Right.uf2",
            "NocFreeDirect_Dongle.uf2",
            "build_release.py",
        ):
            self.assertIn(name, readme)
        for target in re.findall(r"\[[^]]+\]\(([^)]+)\)", readme):
            if "://" not in target and not target.startswith("#"):
                self.assertTrue((ROOT / target).exists(), target)


if __name__ == "__main__":
    unittest.main()

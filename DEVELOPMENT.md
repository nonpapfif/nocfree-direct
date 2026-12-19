# NocFree Direct development notes

Technical reference for building, flashing and maintaining the firmware. User-facing install
steps are in [README.md](README.md); recovery is in [RECOVERY.md](RECOVERY.md).

## Status

- Project: active (current state in local `STATUS.md`). Work branch `direct-dongle`,
  merged to `main` (renamed from `master` on 2026-12-16).
- 2026-12-11: left, right and dongle flashed from commit `ed0da32` artifacts on one ANSI set
  (macOS). Verified by the user: wired typing on each half, wireless first-time pairing of both
  halves to the dongle, typing and cross-half Cmd/Shift through the dongle.
- 2026-12-11 later: all three reflashed from `859c261` (battery report, plain Caps Lock). The
  feature report read back from all three parts on USB (left/right 100 %, charging).
- Battery over BLE verified: with both halves unplugged the dongle feature report gave left/right
  100 %, not charging (read by battery-bar).
- User verified Caps Lock input switching and no wireless drops in first use.
- Not yet verified: percent calibration, deep sleep and wake, reconnect after sleep, long-run stability, battery life,
  desk-distance range, stale-key release on a dropped link.
- macOS does not share Shift/Cmd between two USB keyboards. In wired mode (both halves on USB)
  cross-half modifiers need Karabiner-Elements, which merges devices into one virtual keyboard.
  The dongle merges in firmware, so wireless mode needs nothing.
- 2026-12-13 review fixes, built and host-tested, **not flashed**. Halves only; the dongle UF2
  is byte-identical to the deployed one. `NocFreeDirect_ANSI_Left.uf2`
  `1d2f43aba35cf7d989ace10b048722ae25fbc84ac091961b7f0db5651fa2403d`,
  `NocFreeDirect_ANSI_Right.uf2`
  `1dc95fabbed764399d6b2d5da454aa3b21c9b10d4520cd15ccb8dc037077afae`. Changes: an expander port
  that fails to read keeps its last value for up to 100 ms and then reads as released (no repeat
  press on a short I2C error, no held key while the bus is down); Fn must stay held for the whole
  3 s / 5 s hold; a BLE frame that was not delivered is resent after 200 ms. Physical checks
  after flashing a half: normal typing and Caps Lock on USB and wireless; `Fn+5` (right `Fn+0`)
  held 3 s enters the bootloader; Fn released after 1 s with `5` still held for 5 s does
  nothing; `Fn+Tab` released Fn after 1 s with Tab held 6 s types Tab and does not pair; full
  `Fn+Tab` 5 s still pairs. Rollback: the deployed `859c261` UF2s
  (`git show 859c261:firmware/<name>.uf2`; left `57f73a440a9d2a94…`, right
  `d43f76765d3eee4b…`).
- 2026-12-13 sleep tier (includes the review fixes above), built and host-tested, and flashed
  to left and right from `35fbd5e` (both returned on USB); the dongle UF2 is unchanged and was
  not flashed. User report: after a break of more than 10 minutes on battery the board
  reconnected quickly on the first key. Not yet confirmed: whether the wake key itself was
  typed (the user thinks the first key was lost; cause not yet found) and the other checks
  below. A host log of the dongle battery report showed both links drop on idle (left 17:12:20,
  right 17:12:22) and stay down. `NocFreeDirect_ANSI_Left.uf2`
  `62325844de0ba0da2c48ce4fcee096a04b87c23ec32af34f5350d6cf41d1488d`,
  `NocFreeDirect_ANSI_Right.uf2`
  `8169991f9a520c6590ef29377fa62445d0ffc16c425758b87fde623301627d68`. See Power. Physical checks
  per half, on battery: after 10 idle minutes battery-bar shows that half disconnected; one tap
  of a letter then types that letter once and the link returns; within 10 minutes the link stays;
  on USB nothing sleeps. Power draw in each tier is not measured.
- 2026-12-13 later: the user found the 2-hour System OFF wake (a reboot) poor, so System OFF was
  removed; link sleep now lasts until a key press. Each new link also turns slave latency off
  until the dongle is ready, so encryption, service discovery and both CCCD writes are not
  delayed by up to 30 skipped connection events (expected faster reconnect, not measured).
  Built and host-tested; flashed to left and right from `01a4a99` (UF2 copy, both returned on
  USB and stayed up); dongle unchanged. `NocFreeDirect_ANSI_Left.uf2`
  `6f6836830e52c814e7e969ba7ebbe0688edc86f90617baba34d5d2688f0f1552`,
  `NocFreeDirect_ANSI_Right.uf2`
  `304defbe3bce1ceb0a5bb6930bcf7c6d6905f32b65e3049a548f9b20dcfc092a`; dongle unchanged. Physical
  checks: after more than 2 idle hours on battery a key reconnects without a reboot (no boot
  delay). Idle drain over days is not measured; System OFF used to cut it.
- 2026-12-14: the user reported that 01a4a99 works well in use; whether the wake key itself is
  typed was not checked separately. The `342ee62` artifacts (halves from `01a4a99`, dongle
  byte-identical since `859c261`) were rebuilt with the same SHA-256 and published as the
  `v0.1.0` pre-release.
- 2026-12-18: every BLE disconnect (each link sleep or drop) erased and rewrote the bond page,
  even with unchanged content (flash wear, about 10k erase cycles per page). The bond store now
  skips the save when the GATT system attributes did not change; a new bond or a real CCCD change
  still saves. Built and host-tested; flashed the same day to left, right and dongle from `1edfd37`
  (UF2 copy, each returned as its firmware on USB). All three UF2s change.
  `NocFreeDirect_ANSI_Left.uf2`
  `7088b4df57455941647c1b4b808c78246c0b64777b584f3ce2cf0c4f348aa5bb`,
  `NocFreeDirect_ANSI_Right.uf2`
  `991b30edf26025df8ed830f8ac3a59efb988183e69496d8a6d572a4374b61bb2`,
  `NocFreeDirect_Dongle.uf2`
  `e80d62a171e0bc49b0b042465cc9fe52fb68881b262a6f7829fd69367e4f05e4`. Physical checks after
  flashing: each half reconnects and types after a link sleep (more than 10 idle minutes on
  battery); after a link sleep, unplugging the dongle and plugging it back, both halves reconnect
  without pairing; a fresh pairing (`Fn+Tab` / `Fn+Backspace` 5 s) survives a dongle replug.
  Rollback: the `v0.1.0` UF2s (`git show 2a5391f:firmware/<name>.uf2`).
- 2026-12-19: the owner reported that the `1edfd37` physical checks above and the wake-key check
  (more than 11 idle minutes on battery, one letter typed exactly once) all pass.
- Current state and next task: local `STATUS.md` (not in Git).

## Design

Every half is a complete keyboard. There is no split link, no host Bluetooth HID, and no
profile switching.

- Each half scans only its own keys and runs the keymap for those keys. Its Fn layer is
  activated only by its own Fn key (left raw 32, right raw 79).
- Output follows USB power on that half:
  - USB power present: the half enumerates as a USB HID keyboard (plus consumer and pointer)
    named `NocFree Direct Left` or `NocFree Direct Right`, with a CDC port for the 1200-baud
    bootloader touch. BLE is off.
  - USB power absent: the half is an encrypted, bonded BLE peripheral of the dongle at +8 dBm.
    It sends absolute sequenced report frames (modifiers, NKRO bitmap, consumer) only after the
    dongle has enabled notifications, and resends a held frame every 200 ms. Connection: 7.5 ms
    interval, latency 30, 2 s supervision timeout. Advertising: 20 ms for 10 s after a disconnect or
    key press, then 250 ms for 50 s, then 1 s. Its
    advertisement carries the half role and whether it is in pairing mode.
  - Switching releases all keys on the output that was left.
- The dongle is a BLE central with one link per role (left, right). It keeps the latest frame
  of each role and sends one merged USB report: modifiers and key bitmaps are OR-ed, and the
  consumer usage is the most recent non-zero one. A disconnect clears that role at once.

## Power

Battery power only; on USB power nothing sleeps. The timer counts from the last new key press
(releases and held keys do not count).

- 0-10 min: connected or advertising as usual.
- 10 min: link sleep. The half drops the dongle link and stops advertising but stays in System ON
  with RAM kept. Key scanning waits on the expander interrupt only (no 250 ms safety scan; the
  PCA9555 INT line stays low until read and the GPIO wait is level-based, so a press is not
  missed). A new key press restarts 20 ms advertising. Frames since that press are kept (64-frame
  queue) and sent in order once the dongle has enabled both notifications and 50 ms more have
  passed, if the link is back within 5 s; later links send only the current state.
- No System OFF: link sleep lasts until a key press or USB power.

## Pairing

The dongle bonds one left and one right half. Hold `Fn+Tab` on the left or `Fn+Backspace` on
the right for 5 seconds. That half clears its own bond and advertises in pairing mode (a
never-paired half does this by itself). The dongle replaces the bond of that role only when
the half advertises pairing mode. Pairing-mode advertising stops after 120 s; a key press restarts it. While pairing, the left blue LED (right red LED) blinks briefly once a second. All LEDs are otherwise off.

## Keys that stay half-local

| Key (with own Fn) | Action |
|---|---|
| `Fn+Esc` (left) | restart this half |
| `Fn+5` (left), `Fn+0` or `Fn+Delete` (right), both held 3 s | this half to UF2 bootloader |
| `Fn+F1..F12` | media, volume, brightness, Task View (left F3, F4), browser keys |
| `Fn+Tab` (left) | types Tab, both held 5 s pairs |
| `Fn+Backspace` (right) | types Backspace, both held 5 s pairs |
| Caps Lock (left) | plain key: Caps Lock down on press, up on release, no tap-hold |

Releasing Fn cancels a 3 s or 5 s hold; the key keeps its action, and a new hold starts when Fn
is pressed again.

Dropped: cross-half Fn combos, the Caps hold layer (arrows, Home, End, mouse movement, wheel and
buttons), OS mode switching (`Fn+M`, `Fn+N`), `Fn+1/2/3` profiles,
the battery text (`Fn+I`), NocFree Link remapping, and the backlight (pins are driven off).
Battery percent is reported to host apps only (see Battery report).

## Battery report

Each half samples its battery at boot and every 60 s (SAADC on P0_04 through the divider that
the enable pin P0_31 right or P0_05 left switches on, SAADC enabled only during the sample) and
keeps a 0-100 percent, 0xFF when unknown. Over BLE the half sends it to the dongle on a separate
notify characteristic (`f3641502-00b0-4240-ba50-05ca45bf8abc`, one byte) after the dongle enables
its notifications: at connection, on any change, and at least every 5 minutes. Key frames are not
affected.

The dongle and each half on USB expose one extra HID interface (last interface, so the keyboard,
consumer and CDC interfaces keep their numbers): usage page `0xFF60`, usage `0x62`, one Feature
report with report ID `0x02`. Read it with GET_REPORT (Feature, ID 2). The data is 4 bytes; the
report on the wire is `02 LL LF RL RF` (host APIs that take the ID separately, such as hidapi
`get_feature_report`, expect the ID as the first buffer byte and return 5 bytes).

| Byte | Meaning |
|---|---|
| 0 | left percent 0-100, `0xFF` never received |
| 1 | left flags: bit0 connected now, bit1 charging / USB powered |
| 2 | right percent, same coding |
| 3 | right flags |

Dongle: a slot keeps the last percent after a disconnect with bit0 clear, bit1 is always 0.
Half on USB: only its own slot is filled, with bit0 and bit1 set; the other slot is `0xFF`, 0.
Charging means USB power is present, not that the cell is charging.

Descriptor bytes (`usb_descriptor::VENDOR_REPORT_DESCRIPTOR`):
`06 60 ff 09 62 a1 01 85 02 09 63 15 00 26 ff 00 75 08 95 04 b1 02 c0`.
The percent curve is the upstream one (stock 2.31 V = 0 % to 3.30 V = 100 %); it has not been
calibrated against a measured cell on this hardware.

## Build

```text
rustup target add thumbv7em-none-eabihf
rustup component add llvm-tools-preview
python3 -m pip install adafruit-nrfutil==0.5.3.post16
python3 -B tools/build_release.py --layout ANSI --dongle
```

The builder formats, tests, runs Clippy, builds `left`, `right` and `dongle`, packs UF2s with
`tools/nocfree_uf2.py`, and runs the Python contract tests. It writes:

- `firmware/NocFreeDirect_ANSI_Left.uf2`
- `firmware/NocFreeDirect_ANSI_Right.uf2`
- `firmware/NocFreeDirect_Dongle.uf2`

Binaries and serial DFU packages go to `target/release-artifacts`. Host tests alone:
`cargo test --target aarch64-apple-darwin`.

On this Mac the toolchain is set up as:

```text
export PATH="$PWD/.tools/venv/bin:/opt/homebrew/opt/rustup/bin:$PATH"
export LIBCLANG_PATH=/Library/Developer/CommandLineTools/usr/lib
```

`.tools/venv` holds `adafruit-nrfutil`. Release builds are reproducible: the same commit gives the
same UF2 SHA-256.

## Flash (macOS)

Only with the owner's approval, one part at a time. Find the part's CDC port by its USB serial
(`ioreg -r -c IOUSBHostDevice -l -w0`), set it to 1200 baud to enter the serial DFU bootloader
(`239a:002a`, same port name), then:

```text
.tools/venv/bin/adafruit-nrfutil dfu serial --package target/release-artifacts/<Part>_DFU.zip \
  --port /dev/cu.usbmodemXXXX --baudrate 115200
```

Success needs `Device programmed.` and the part returning as `NocFree Direct Left/Right/Dongle`.
Wait a few seconds after the bootloader port appears: starting `adafruit-nrfutil` at once failed
with "Target is not in DFU mode", and one later run printed `Device programmed.` but left the half
in the bootloader with a partial image.

The bootloader also mounts a UF2 drive named `NocFree &`. Copying the part's UF2 onto it
(`cp -X firmware/<name>.uf2 "/Volumes/NocFree &/"`) flashes it and resets into the firmware. The
drive then vanishes, so macOS reports a disk that was not ejected; that is expected. The
keyboard firmware itself has no storage interface.

## Restore stock firmware

Official V2.4.5 files (the version this set shipped with) are kept outside git in
`.tools/factory/v2.4.5/`: UF2s, the vendor Mac recovery app archive, and its serial DFU packages
in `app-zips/` (`left_ansi.zip`, `right_ansi.zip`, `dongle.zip`). Flash them with the same
1200-baud touch and `adafruit-nrfutil dfu serial` command. Restore all three parts together.

## Memory

Flash origin and length in `memory.x`, the SoftDevice and bootloader ranges, and the storage
area (`0x65000..0x6cfff`; bond slots use `0x69000` and `0x6a000`) are unchanged. SoftDevice link
counts are per binary: halves use one peripheral link, the dongle uses two central links.
All use RAM origin `0x20010000`. See [HANDOFF_en.md](HANDOFF_en.md) for the unverified RAM
assumption.

## Layouts

ANSI is the only layout that is built and tested. See [LAYOUTS.md](LAYOUTS.md).

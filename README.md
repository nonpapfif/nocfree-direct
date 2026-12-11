# NocFree Direct

Independent `no_std` Rust firmware for the nRF52833-based NocFree & split keyboard
(Embassy plus nrf-softdevice S140 7.3.0). It started from
[`NocFreeKB/NocFree-and-zmk`](https://github.com/NocFreeKB/NocFree-and-zmk) behavior and is not an
official NocFree release.

> [!CAUTION]
> This design has been verified only by host tests and ARM builds. Nothing here has been flashed
> to hardware. Read [RECOVERY.md](RECOVERY.md) before flashing, and flash one half at a time.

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

## Pairing

The dongle bonds one left and one right half. Hold `Fn+Tab` on the left or `Fn+Backspace` on
the right for 5 seconds. That half clears its own bond and advertises in pairing mode (a
never-paired half does this by itself). The dongle replaces the bond of that role only when
the half advertises pairing mode. Pairing-mode advertising stops after 120 s; a key press restarts it. While pairing, the left blue LED (right red LED) blinks briefly once a second. All LEDs are otherwise off.

## Keys that stay half-local

| Key (with own Fn) | Action |
|---|---|
| `Fn+Esc` (left) | restart this half |
| `Fn+5` (left), `Fn+0` or `Fn+Delete` (right), held 3 s | this half to UF2 bootloader |
| `Fn+F1..F12` | media, volume, brightness, Task View (left F3, F4), browser keys |
| `Fn+Tab` (left) | types Tab, hold 5 s pairs |
| `Fn+Backspace` (right) | types Backspace, hold 5 s pairs |
| Caps Lock hold 1 s (left) | layer 2 for left-half keys (arrows, Home, End, buttons) |

Dropped with the split link: cross-half Fn combos, mouse movement and wheel on the right half
while Caps is held on the left, OS mode switching (`Fn+M`, `Fn+N`), `Fn+1/2/3` profiles,
the battery text (`Fn+I`), NocFree Link remapping, battery sampling, and the backlight (pins are
driven off).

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

## Memory

Flash origin and length in `memory.x`, the SoftDevice and bootloader ranges, and the storage
area (`0x65000..0x6cfff`; bond slots use `0x69000` and `0x6a000`) are unchanged. SoftDevice link
counts are per binary: halves use one peripheral link, the dongle uses two central links.
All use RAM origin `0x20010000`. See [HANDOFF_en.md](HANDOFF_en.md) for the unverified RAM
assumption.

## Layouts

ANSI is the only layout that is built and tested. See [LAYOUTS.md](LAYOUTS.md).

# NocFree Direct handoff

Branch `direct-dongle`. Treat the worktree, tests and artifact hashes as authority. Never flash
without explicit user approval, and do not open serial ports of connected devices.

## Architecture

- `src/half.rs`: whole left and right runtime. `src/bin/left.rs` and `src/bin/right.rs` only
  bind interrupts and call `half::run(Half::Left | Half::Right, Irqs)`.
- `src/bin/dongle.rs`: BLE central, one link per role, merged USB report.
- Pure, host-tested logic: `dongle_protocol.rs` (frames, role advertising, link decision, merge),
  `output_policy.rs` (VBUS output and release), `report.rs` (per-half key engine),
  `keymap.rs` (layers, pairing keys).
- Bond slots: halves use slot 0 (page `0x69000`); the dongle uses slot 0 for left and slot 1
  for right (`0x69000`, `0x6a000`). Records carry a slot tag, so old split or profile records
  are ignored.

## Open items and assumptions

1. The required SoftDevice RAM was not measured on hardware. Halves use fewer links than the old
   left. The dongle uses two central links, as the old left used one peripheral and one central.
   `Softdevice::enable` panics when RAM is too small, and the panic handler reboots to the UF2
   bootloader. If it happens, read the logged start address and lower RAM ORIGIN in `memory.x`
   only for that binary.
2. VBUS means USB power, not USB enumeration. A charger on a half selects USB output.
3. The right half now enters system off after 5 idle minutes using its key interrupt pin P0_05
   as wake pin, like the left uses P0_31. Not checked on hardware.
4. BLE frames carry no pointer data, so mouse keys work only on USB output.
5. Advertising is staged (20 ms, 250 ms, 1 s). The dongle requests 7.5 ms, latency 30, 2 s timeout.
6. Fn+Tab and Fn+Backspace type normally; the 5 s hold pairs and stops the key.
7. Backlight (pin P0_20 low = off) and low-battery LED are gone, and battery sampling was removed.
   Pin P0_20 is driven low as a plain output, assuming low means off as the old inverted PWM did.

## Regression invariants

- Preserve flash, SoftDevice, bootloader, UICR and factory ranges.
- Keep the 1200-baud CDC recovery on both halves and the dongle.
- A role that disconnects must clear its frame in the dongle immediately.
- Only a half that advertises pairing mode may replace a dongle bond.

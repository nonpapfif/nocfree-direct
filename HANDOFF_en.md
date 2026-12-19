# NocFree Direct handoff

Branch `main` (renamed from `master` on 2026-12-16; `direct-dongle` merged). Treat the worktree, tests and artifact hashes as authority. Never flash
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

1. SoftDevice RAM fits: on 2026-12-11 all three binaries booted on hardware and both halves
   connected to the dongle at the same time. The exact required RAM start was not read.
2. VBUS means USB power, not USB enumeration. A charger on a half selects USB output.
3. On battery each half drops its link after 10 idle minutes (System ON, key-interrupt wake,
   frames since the wake key replayed if the link returns within 5 s). There is no System OFF
   (removed on request: a reboot on wake was too slow). The link drop is seen on hardware;
   the wake key was reported lost once on `35fbd5e` (2026-12-13, after a break of more than
   10 minutes; which key is unknown). Reconnect time and sleep current are not measured.
   Code reading (2026-12-16): the wake press is queued before advertising restarts and is lost
   only when the link is not ready within `WAKE_REPLAY_MS` (5 s) of the wake. On `35fbd5e` the
   link setup ran with slave latency 30, so the half could skip up to 30 connection events
   (232 ms) before each encryption, discovery and CCCD exchange; that is the most likely way
   past 5 s. `01a4a99` disables latency until the dongle is ready. The owner
   reported the wake-key check passing on `1edfd37` (2026-12-19). Unlikely: host display sleep and screensaver (both off in current settings).
   Ruled out: dongle sequence state (a new receiver per link), and notifications before the
   dongle handler (the half waits for the battery CCCD write plus 50 ms; the dongle starts its
   handler right after that write).
4. BLE frames carry no pointer data, so mouse keys work only on USB output.
5. Advertising is staged (20 ms, 250 ms, 1 s). The dongle requests 7.5 ms, latency 30, 2 s timeout.
   The half disables slave latency from connection until both CCCD writes plus 50 ms.
6. Fn+Tab and Fn+Backspace type normally; the 5 s hold pairs and stops the key.
7. Backlight (pin P0_20 low = off) and low-battery LED are gone. Pin P0_20 is driven low as a plain output, assuming low means off as the old inverted PWM did.
8. The dongle starts its notification receiver after both CCCD writes, so the half waits for
   both writes (battery one up to 1 s) and 50 ms before its first report. Outside a link-sleep
   wake, a new link sends only the current state, so a tap made while disconnected is lost.
   A wake replay holds at most 64 frames (32 taps); older frames are dropped first.
9. Bond writes erase the slot page and then write it. Power loss between the two loses that
   bond, and the role needs pairing again. Since 2026-12-18 a disconnect writes only when the
   GATT system attributes changed, so this happens on pairing, not on every link sleep.
10. `embassy-nrf` feature `nfc-pins-as-gpio` and its default reset-pin setup write UICR at boot
    when the stored value differs, then reset. Values on this set were not read. Changing this
    needs a separate hardware check (repository rule 3).

## Regression invariants

- Preserve flash, SoftDevice, bootloader, UICR and factory ranges.
- Keep the 1200-baud CDC recovery on both halves and the dongle.
- A role that disconnects must clear its frame in the dongle immediately.
- Only a half that advertises pairing mode may replace a dongle bond.

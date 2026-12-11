# DFU and recovery

NocFree & has no external reset button. Do not short undocumented PCB pads. Each half and the
dongle keep an independent 1200-baud recovery path, in addition to the Fn shortcuts.

## Protected flash ranges

| Range | Purpose | Policy |
|---|---|---|
| `0x00000..0x26fff` | MBR + S140 7.3.0 | Preserve |
| `0x27000..0x64fff` | Rust application | Writable |
| `0x65000..0x68fff` | reserved | Preserve |
| `0x69000..0x69fff` | bond slot 0 (half: dongle, dongle: left) | Persisted data |
| `0x6a000..0x6afff` | bond slot 1 (dongle: right) | Persisted data |
| `0x6b000..0x6cfff` | reserved | Preserve |
| `0x6d000..0x73fff` | factory filesystem | Preserve |
| `0x74000..0x7ffff` | Adafruit UF2 bootloader/metadata | Preserve |

The UF2 packer rejects applications crossing `0x65000`.

## Recovery entry points

- Left or right Rust CDC opened at 1200 baud: UF2 bootloader of that half.
- Dongle Rust CDC opened at 1200 baud: UF2 bootloader of the dongle.
- Dongle CDC at 2400 baud: clear both dongle bonds and restart.
- Hold `Fn+5` (left) or `Fn+0` / `Fn+Delete` (right) for three seconds: UF2 bootloader of that half.
- `Fn+Esc` on the left: restart, not DFU.
- An unhandled panic stores GPREGRET `0x57` and restarts into the UF2 bootloader.

A half exposes its CDC port only while USB power is present.

## Identifying the correct device

| Role | USB ID | Serial |
|---|---|---|
| Direct left | `2886:8029` | `RUST-LEFT` |
| Direct right | `1d50:615e` | `RUST-RIGHT` |
| Direct dongle | `239a:80d8` | `RUST-DONGLE` |

Check the product string (`NocFree Direct Left`, `NocFree Direct Right`, `NocFree Direct Dongle`)
before touching a port. Copy only the matching file from `firmware`:

- `NocFreeDirect_ANSI_Left.uf2`
- `NocFreeDirect_ANSI_Right.uf2`
- `NocFreeDirect_Dongle.uf2`

A serial DFU package from `target/release-artifacts` can be sent only to a verified bootloader port:

```text
adafruit-nrfutil dfu serial --package NocFreeDirect_ANSI_Right_DFU.zip --port PORT --baudrate 115200
```

Treat success as: no failure text, `Device programmed.`, and the expected role returning.

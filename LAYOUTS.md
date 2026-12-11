# Layout variants

The firmware selects one physical layout at compile time through a Cargo feature. ANSI is the
default and the only layout that the build script builds and tests.

| Layout | Source module | Left | Right | Status |
|---|---|---:|---:|---|
| ANSI | `src/keymap/ansi.rs` | 37 | 47 | built and tested |
| ISO | `src/keymap/iso.rs` | 38 | 47 | source kept, not built |
| JIS | `src/keymap/jis.rs` | 37 | 48 | source kept, used only for the dongle bitmap size |
| KR | `src/keymap/kr.rs` | 39 | 50 | source kept, not built |

The dongle is built with `layout-jis` because it has the largest key bitmap (19-byte keyboard
report). Halves send a zero-padded 19-byte frame, so any layout works with the one dongle image.

Shared behavior lives in `src/keymap.rs`. Each layout module owns its physical counts,
visual-to-raw transform, HID usages, Fn positions and PCA9555 addresses.

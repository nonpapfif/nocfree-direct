# Status

Lifecycle: active (2026-12-16). History log: [DEVELOPMENT.md](DEVELOPMENT.md) (Status);
open items and invariants: [HANDOFF_en.md](HANDOFF_en.md).

## Current state

- Halves run `01a4a99` (link sleep after 10 idle minutes on battery, no System OFF, slave latency
  off during link setup). Dongle runs `859c261`. Both flashed and in daily use.
- Public `v0.1.0` pre-release (2026-12-14) ships these builds; `main` = `origin/main`.
- Wake key lost once on `35fbd5e`. Code reading points to slave latency during link setup,
  fixed in `01a4a99`. Not confirmed on hardware (HANDOFF_en.md item 3).
- Not measured: reconnect time, sleep current, battery life, range.

## Next task

One week of daily wireless use on `01a4a99` with the sleep and wake checks.
Done when the owner reports no stuck key, no lost pairing, no missed right-half key, and the
wake key typed once after more than 11 idle minutes on battery, on each half.

## Open owner questions

- Wake-key check on each half: rest more than 11 minutes on battery, tap one letter in a text
  field. Was it typed exactly once?

## Task type -> worker

| Task | Worker | Reason |
|---|---|---|
| Firmware change (Rust, no_std) | Sonnet, effort high | Embedded timing and BLE need care |
| Review of a firmware change | Opus, effort high | Different model from the implementer |
| Docs and README edits | Sonnet, effort medium | Bilingual text, small scope |
| Hardware flash and physical test | Owner only | Repository rule 19 |

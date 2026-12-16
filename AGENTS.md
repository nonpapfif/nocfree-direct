# Repository working rules

Apply `$project-standards`. Verification: `python3 -B tools/build_release.py --layout ANSI --dongle` with the environment in DEVELOPMENT.md (Build). Hardware status, flashing and stock restore are in DEVELOPMENT.md and RECOVERY.md. README.md is the bilingual (Korean and English) user guide. Current state and the next task are in STATUS.md (local only, gitignored); only the lead edits it.

1. Reliability comes before new features.
2. Preserve independent DFU and stock-recovery paths for both halves.
3. Never modify the MBR, SoftDevice, bootloader, factory filesystem, protected flash ranges, or UICR without separate verification.
4. Work one phase at a time and do not advance until its acceptance criteria pass.
5. Run automated checks before requesting a hardware test.
6. Give every behavior change an exact physical-test checklist with artifact names and hashes.
7. Each half is an independent keyboard. It owns its keymap, layers, key state, HID reports and output selection.
8. The dongle keeps the latest frame per role and sends one merged report; a role that disconnects is cleared at once.
9. Absolute sequenced report frames, not relative events, cross the BLE link.
10. The backlight stays off; its pin is driven low at boot and before system-off.
11. Prove dongle recovery before flashing feature firmware to it.
12. ANSI is the only locally hardware-verified layout.
13. ISO and JIS/JP variants remain Experimental until tested on matching hardware. KR mapping was tested on one matching hardware set; keep its remaining transport and revision limits documented.
14. Never guess an electrical scan mapping.
15. Persisted layout data must include record version, layout identity, key count, and CRC.
16. Firmware filenames must identify the hardware role and layout.
17. Do not treat reported factory-firmware battery life as Rust-firmware power data.
18. Record current real-hardware regressions even when older documentation says Complete.
19. Do not flash or copy firmware to hardware without explicit user authorization for that deployment.
20. After each completed feature, run the relevant automated and physical tests, update documentation, and commit the verified result.

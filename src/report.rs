use crate::keymap::{Action, KEY_COUNT, layered_action};

pub const FIRST_BITMAP_USAGE: u8 = 0x04;
#[cfg(feature = "layout-jis")]
pub const LAST_BITMAP_USAGE: u8 = 0x8a;
#[cfg(not(feature = "layout-jis"))]
pub const LAST_BITMAP_USAGE: u8 = 0x73;
pub const KEY_BITMAP_BITS: u8 = LAST_BITMAP_USAGE - FIRST_BITMAP_USAGE + 1;
pub const KEY_BITMAP_BYTES: usize = KEY_BITMAP_BITS.div_ceil(8) as usize;
pub const KEYBOARD_REPORT_BYTES: usize = 2 + KEY_BITMAP_BYTES;
pub const DFU_HOLD_MS: u64 = 3_000;
pub const PAIR_HOLD_MS: u64 = 5_000;
pub const CAPS_TAPPING_TERM_MS: u64 = 1_000;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(C)]
pub struct KeyboardReport {
    pub modifiers: u8,
    pub reserved: u8,
    pub keys: [u8; KEY_BITMAP_BYTES],
}

impl KeyboardReport {
    pub fn as_bytes(&self) -> &[u8; KEYBOARD_REPORT_BYTES] {
        unsafe { &*(self as *const Self as *const [u8; KEYBOARD_REPORT_BYTES]) }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(C)]
pub struct PointerReport {
    pub buttons: u8,
    pub x: i8,
    pub y: i8,
    pub wheel: i8,
}

impl PointerReport {
    pub fn as_bytes(&self) -> &[u8; POINTER_REPORT_BYTES] {
        unsafe { &*(self as *const Self as *const [u8; POINTER_REPORT_BYTES]) }
    }

    const fn has_motion(self) -> bool {
        self.x != 0 || self.y != 0 || self.wheel != 0
    }
}

pub const POINTER_REPORT_BYTES: usize = 4;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ReportFrame {
    pub keyboard: KeyboardReport,
    pub consumer: u16,
    pub pointer: PointerReport,
}

impl ReportFrame {
    pub const EMPTY: Self = Self {
        keyboard: KeyboardReport {
            modifiers: 0,
            reserved: 0,
            keys: [0; KEY_BITMAP_BYTES],
        },
        consumer: 0,
        pointer: PointerReport {
            buttons: 0,
            x: 0,
            y: 0,
            wheel: 0,
        },
    };
}

pub fn usage_report(usage: u8, modifiers: u8) -> KeyboardReport {
    let mut report = KeyboardReport {
        modifiers,
        ..KeyboardReport::default()
    };
    if (FIRST_BITMAP_USAGE..=LAST_BITMAP_USAGE).contains(&usage) {
        let index = (usage - FIRST_BITMAP_USAGE) as usize;
        report.keys[index / 8] |= 1 << (index & 7);
    }
    report
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Command {
    #[default]
    None,
    Reset,
    Boot,
    Pair,
    KeyTap(u8),
}

impl Command {
    const fn from_action(action: Action) -> Self {
        match action {
            Action::Reset => Command::Reset,
            _ => Command::None,
        }
    }

    fn held(action: Action, held_ms: u64) -> Self {
        match action {
            Action::Boot if held_ms >= DFU_HOLD_MS => Command::Boot,
            Action::PairKey(_) if held_ms >= PAIR_HOLD_MS => Command::Pair,
            _ => Command::None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Effects {
    pub keyboard: KeyboardReport,
    pub consumer: u16,
    pub pointer: PointerReport,
    pub keyboard_changed: bool,
    pub consumer_changed: bool,
    pub pointer_changed: bool,
    commands: [Command; 8],
    command_count: usize,
}

impl Effects {
    pub fn commands(&self) -> &[Command] {
        &self.commands[..self.command_count]
    }
}

pub struct ReportEngine {
    snapshot: u128,
    assigned: [Action; KEY_COUNT],
    default_layer: u8,
    keyboard: KeyboardReport,
    consumer: u16,
    pointer: PointerReport,
    pressed_at: [u64; KEY_COUNT],
    hold_triggered: u128,
    caps_layer_held: u128,
}

impl Default for ReportEngine {
    fn default() -> Self {
        Self {
            snapshot: 0,
            assigned: [Action::Transparent; KEY_COUNT],
            default_layer: 0,
            keyboard: KeyboardReport::default(),
            consumer: 0,
            pointer: PointerReport::default(),
            pressed_at: [0; KEY_COUNT],
            hold_triggered: 0,
            caps_layer_held: 0,
        }
    }
}

impl ReportEngine {
    pub fn apply_snapshot(&mut self, snapshot: u128) -> Effects {
        self.apply_snapshot_at(snapshot, 0)
    }

    pub fn apply_snapshot_at(&mut self, snapshot: u128, now_ms: u64) -> Effects {
        self.apply_snapshot_with_at(snapshot, now_ms, layered_action)
    }

    pub fn apply_snapshot_with(
        &mut self,
        snapshot: u128,
        mut resolve: impl FnMut(u8, usize) -> Action,
    ) -> Effects {
        self.apply_snapshot_with_at(snapshot, 0, &mut resolve)
    }

    pub fn apply_snapshot_with_at(
        &mut self,
        snapshot: u128,
        now_ms: u64,
        mut resolve: impl FnMut(u8, usize) -> Action,
    ) -> Effects {
        let snapshot = snapshot & ((1_u128 << KEY_COUNT) - 1);
        let changed = self.snapshot ^ snapshot;
        let mut active_layer = self.default_layer;
        for raw in 0..KEY_COUNT {
            if snapshot & (1_u128 << raw) == 0 {
                continue;
            }
            let action = if self.snapshot & (1_u128 << raw) != 0 {
                self.assigned[raw]
            } else {
                resolve(0, raw)
            };
            match action {
                Action::Fn => active_layer = active_layer.max(1),
                Action::LayerMomentary(layer) => active_layer = active_layer.max(layer),
                Action::CapsLayer { layer, .. } if self.caps_layer_should_hold(raw, now_ms) => {
                    self.caps_layer_held |= 1_u128 << raw;
                    active_layer = active_layer.max(layer);
                }
                _ => {}
            }
        }
        let mut commands = [Command::None; 8];
        let mut command_count = 0;
        let mut push = |command: Command| {
            if command != Command::None && command_count < commands.len() {
                commands[command_count] = command;
                command_count += 1;
            }
        };

        for raw in 0..KEY_COUNT {
            let bit = 1_u128 << raw;
            if changed & bit == 0 {
                continue;
            }
            if snapshot & bit == 0 {
                let caps_layer_held = self.caps_layer_should_hold(raw, now_ms);
                if self.hold_triggered & bit == 0 {
                    let held_ms = now_ms.saturating_sub(self.pressed_at[raw]);
                    push(match self.assigned[raw] {
                        Action::CapsLayer { tap, .. } if !caps_layer_held => Command::KeyTap(tap),
                        action => Command::held(action, held_ms),
                    });
                }
                self.assigned[raw] = Action::Transparent;
                self.hold_triggered &= !bit;
                self.caps_layer_held &= !bit;
                continue;
            }

            let base = resolve(0, raw);
            let mut action = if matches!(
                base,
                Action::Fn | Action::LayerMomentary(_) | Action::CapsLayer { .. }
            ) {
                base
            } else if active_layer != 0 {
                match resolve(active_layer, raw) {
                    Action::Transparent => base,
                    layer_action => layer_action,
                }
            } else {
                base
            };
            if let Action::LayerToggle(layer) = action {
                self.default_layer = layer;
                action = Action::NoAction;
            }
            self.assigned[raw] = action;
            self.pressed_at[raw] = now_ms;
            push(Command::from_action(action));
        }

        for raw in 0..KEY_COUNT {
            let bit = 1_u128 << raw;
            if snapshot & bit == 0 || self.hold_triggered & bit != 0 {
                continue;
            }
            let held_ms = now_ms.saturating_sub(self.pressed_at[raw]);
            let command = Command::held(self.assigned[raw], held_ms);
            if command != Command::None {
                push(command);
                self.hold_triggered |= bit;
            }
        }

        self.snapshot = snapshot;
        let old_keyboard = self.keyboard;
        let old_consumer = self.consumer;
        let old_pointer = self.pointer;
        self.rebuild_reports();

        Effects {
            keyboard: self.keyboard,
            consumer: self.consumer,
            pointer: self.pointer,
            keyboard_changed: self.keyboard != old_keyboard,
            consumer_changed: self.consumer != old_consumer,
            pointer_changed: self.pointer != old_pointer || self.pointer.has_motion(),
            commands,
            command_count,
        }
    }

    fn rebuild_reports(&mut self) {
        let mut keyboard = KeyboardReport::default();
        let mut consumer = 0;
        let mut pointer = PointerReport::default();
        for raw in 0..KEY_COUNT {
            if self.snapshot & (1_u128 << raw) == 0 {
                continue;
            }
            let action = match self.assigned[raw] {
                Action::PairKey(_) if self.hold_triggered & (1_u128 << raw) != 0 => {
                    Action::NoAction
                }
                Action::PairKey(usage) => Action::Key(usage),
                action => action,
            };
            match action {
                Action::Key(usage @ 0xe0..=0xe7) => keyboard.modifiers |= 1 << (usage - 0xe0),
                Action::Key(usage @ FIRST_BITMAP_USAGE..=LAST_BITMAP_USAGE) => {
                    let index = (usage - FIRST_BITMAP_USAGE) as usize;
                    keyboard.keys[index / 8] |= 1 << (index & 7);
                }
                Action::Chord { modifiers, key } => {
                    keyboard.modifiers |= modifiers;
                    if (FIRST_BITMAP_USAGE..=LAST_BITMAP_USAGE).contains(&key) {
                        let index = (key - FIRST_BITMAP_USAGE) as usize;
                        keyboard.keys[index / 8] |= 1 << (index & 7);
                    }
                }
                Action::Consumer(usage) if consumer == 0 => consumer = usage,
                Action::PointerMove { x, y } => {
                    pointer.x = pointer.x.saturating_add(x);
                    pointer.y = pointer.y.saturating_add(y);
                }
                Action::PointerWheel(wheel) => pointer.wheel = pointer.wheel.saturating_add(wheel),
                Action::PointerButton(button @ 1..=3) => pointer.buttons |= 1 << (button - 1),
                _ => {}
            }
        }
        self.keyboard = keyboard;
        self.consumer = consumer;
        self.pointer = pointer;
    }

    fn caps_layer_should_hold(&self, raw: usize, now_ms: u64) -> bool {
        let bit = 1_u128 << raw;
        self.snapshot & bit != 0
            && (self.caps_layer_held & bit != 0
                || now_ms.saturating_sub(self.pressed_at[raw]) >= CAPS_TAPPING_TERM_MS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keymap::{
        LEFT_FN_RAW, LEFT_KEY_COUNT, RIGHT_FN_RAW, base_action, function_action, layer2_action,
    };
    use crate::scanner::{Half, half_snapshot};

    fn key_is_set(report: &KeyboardReport, usage: u8) -> bool {
        let index = (usage - FIRST_BITMAP_USAGE) as usize;
        report.keys[index / 8] & (1 << (index & 7)) != 0
    }

    fn raw_with_base(action: Action) -> usize {
        (0..KEY_COUNT)
            .find(|raw| base_action(*raw) == action)
            .expect("selected layout contains the base action")
    }

    fn raw_with_function(action: Action) -> usize {
        (0..KEY_COUNT)
            .find(|raw| function_action(*raw) == action)
            .expect("selected layout contains the function action")
    }

    fn local(half: Half, raws: &[usize]) -> u128 {
        let offset = if half == Half::Left {
            0
        } else {
            LEFT_KEY_COUNT
        };
        half_snapshot(
            half,
            raws.iter()
                .fold(0, |bits, raw| bits | (1 << (raw - offset))),
        )
    }

    fn pressed_for(half: Half, usage: u8) -> usize {
        let range = if half == Half::Left {
            0..LEFT_KEY_COUNT
        } else {
            LEFT_KEY_COUNT..KEY_COUNT
        };
        range
            .into_iter()
            .find(|raw| base_action(*raw) == Action::Key(usage))
            .unwrap()
    }

    #[test]
    fn each_half_uses_its_own_fn_for_its_own_function_layer() {
        for (half, fn_raw, usage, consumer) in [
            (Half::Left, LEFT_FN_RAW, 0x3a, 0x006f),
            (Half::Right, RIGHT_FN_RAW, 0x40, 0x00b6),
        ] {
            let key = pressed_for(half, usage);
            let mut engine = ReportEngine::default();
            let with_fn = engine.apply_snapshot(local(half, &[fn_raw, key]));
            assert_eq!(with_fn.consumer, consumer);
            assert_eq!(with_fn.keyboard, KeyboardReport::default());
            let mut engine = ReportEngine::default();
            let without_fn = engine.apply_snapshot(local(half, &[key]));
            assert_eq!(without_fn.consumer, 0);
            assert!(key_is_set(&without_fn.keyboard, usage));
        }
    }

    #[test]
    fn a_half_snapshot_ignores_the_other_halfs_fn_key() {
        let mut engine = ReportEngine::default();
        let left_key = pressed_for(Half::Left, 0x3a);
        let effects = engine.apply_snapshot(local(Half::Left, &[left_key]));
        assert!(key_is_set(&effects.keyboard, 0x3a));
        let mut engine = ReportEngine::default();
        let effects = engine.apply_snapshot(local(Half::Right, &[RIGHT_FN_RAW]));
        assert_eq!(effects.keyboard, KeyboardReport::default());
        assert_eq!(half_snapshot(Half::Left, 1 << 3), 1 << 3);
        assert_eq!(
            half_snapshot(Half::Right, 1 << 3),
            1_u128 << (LEFT_KEY_COUNT + 3)
        );
    }

    #[test]
    fn dfu_shortcut_requires_three_seconds_and_triggers_once() {
        for (half, fn_raw, usage) in [
            (Half::Left, LEFT_FN_RAW, 0x22),
            (Half::Right, RIGHT_FN_RAW, 0x27),
        ] {
            let mut engine = ReportEngine::default();
            let keys = local(half, &[fn_raw, pressed_for(half, usage)]);
            assert!(engine.apply_snapshot_at(keys, 10).commands().is_empty());
            assert!(engine.apply_snapshot_at(keys, 3_009).commands().is_empty());
            assert_eq!(
                engine.apply_snapshot_at(keys, 3_010).commands(),
                &[Command::Boot]
            );
            assert!(engine.apply_snapshot_at(keys, 4_000).commands().is_empty());
        }
    }

    #[test]
    fn left_pair_gesture_is_fn_tab_held_five_seconds_and_a_short_press_is_plain_tab() {
        let tab = pressed_for(Half::Left, 0x2b);
        let keys = local(Half::Left, &[LEFT_FN_RAW, tab]);
        let mut engine = ReportEngine::default();
        let pressed = engine.apply_snapshot_at(keys, 10);
        assert!(pressed.commands().is_empty());
        assert!(key_is_set(&pressed.keyboard, 0x2b));
        assert!(engine.apply_snapshot_at(keys, 5_009).commands().is_empty());
        let paired = engine.apply_snapshot_at(keys, 5_010);
        assert_eq!(paired.commands(), &[Command::Pair]);
        assert!(!key_is_set(&paired.keyboard, 0x2b));
        assert!(engine.apply_snapshot_at(keys, 6_000).commands().is_empty());
        assert!(
            engine
                .apply_snapshot_at(local(Half::Left, &[LEFT_FN_RAW]), 6_001)
                .commands()
                .is_empty()
        );

        let mut engine = ReportEngine::default();
        assert!(key_is_set(
            &engine.apply_snapshot_at(keys, 0).keyboard,
            0x2b
        ));
        let released = engine.apply_snapshot_at(local(Half::Left, &[LEFT_FN_RAW]), 300);
        assert!(released.commands().is_empty());
        assert_eq!(released.keyboard, KeyboardReport::default());
    }

    #[test]
    fn right_pair_gesture_is_fn_backspace_held_five_seconds_and_a_short_press_is_plain() {
        let backspace = pressed_for(Half::Right, 0x2a);
        let keys = local(Half::Right, &[RIGHT_FN_RAW, backspace]);
        let mut engine = ReportEngine::default();
        assert!(key_is_set(
            &engine.apply_snapshot_at(keys, 10).keyboard,
            0x2a
        ));
        assert_eq!(
            engine.apply_snapshot_at(keys, 5_010).commands(),
            &[Command::Pair]
        );
        assert!(engine.apply_snapshot_at(keys, 7_000).commands().is_empty());

        let mut engine = ReportEngine::default();
        engine.apply_snapshot_at(keys, 0);
        assert!(
            engine
                .apply_snapshot_at(local(Half::Right, &[RIGHT_FN_RAW]), 200)
                .commands()
                .is_empty()
        );
    }

    #[test]
    fn media_keys_work_and_the_old_backlight_keys_are_plain_function_keys() {
        let mut engine = ReportEngine::default();
        let f1 = pressed_for(Half::Left, 0x3a);
        let effects = engine.apply_snapshot_at(local(Half::Left, &[LEFT_FN_RAW, f1]), 10);
        assert_eq!(effects.consumer, 0x006f);
        let mut engine = ReportEngine::default();
        let f5 = pressed_for(Half::Left, 0x3e);
        let effects = engine.apply_snapshot_at(local(Half::Left, &[LEFT_FN_RAW, f5]), 0);
        assert!(effects.commands().is_empty());
        assert!(key_is_set(&effects.keyboard, 0x3e));
    }

    #[test]
    fn usage_report_sets_modifiers_and_one_bit() {
        assert_eq!(usage_report(0x04, 2).modifiers, 2);
        assert!(key_is_set(&usage_report(0x04, 0), 0x04));
        assert_eq!(usage_report(0x03, 0), KeyboardReport::default());
    }

    fn caps_layer_action(layer: u8, raw: usize, caps_lock: usize) -> Action {
        if raw == caps_lock && layer <= 1 {
            Action::CapsLayer {
                tap: 0x39,
                layer: 2,
            }
        } else if layer == 0 {
            base_action(raw)
        } else if layer == 2 {
            layer2_action(raw)
        } else {
            Action::Transparent
        }
    }

    #[test]
    fn caps_hold_layer2_taps_caps_lock_and_activates_after_term() {
        let caps_lock = raw_with_base(Action::Key(0x39));
        let a = raw_with_base(Action::Key(0x04));
        let mut engine = ReportEngine::default();

        assert!(
            engine
                .apply_snapshot_with_at(1_u128 << caps_lock, 0, |layer, raw| {
                    caps_layer_action(layer, raw, caps_lock)
                })
                .commands()
                .is_empty()
        );
        assert_eq!(
            engine
                .apply_snapshot_with_at(0, CAPS_TAPPING_TERM_MS - 1, |layer, raw| {
                    caps_layer_action(layer, raw, caps_lock)
                })
                .commands(),
            &[Command::KeyTap(0x39)]
        );

        let mut engine = ReportEngine::default();
        engine.apply_snapshot_with_at(1_u128 << caps_lock, 0, |layer, raw| {
            caps_layer_action(layer, raw, caps_lock)
        });
        let effects = engine.apply_snapshot_with_at(
            (1_u128 << caps_lock) | (1_u128 << a),
            CAPS_TAPPING_TERM_MS,
            |layer, raw| caps_layer_action(layer, raw, caps_lock),
        );
        assert!(key_is_set(&effects.keyboard, 0x50));
        assert!(effects.commands().is_empty());
        let effects =
            engine.apply_snapshot_with_at(1_u128 << a, CAPS_TAPPING_TERM_MS + 1, |layer, raw| {
                caps_layer_action(layer, raw, caps_lock)
            });
        assert!(key_is_set(&effects.keyboard, 0x50));
        assert!(effects.commands().is_empty());
    }

    #[test]
    fn caps_hold_layer2_requires_one_second_on_every_press() {
        let caps_lock = raw_with_base(Action::Key(0x39));
        let i = raw_with_base(Action::Key(0x0c));
        let caps = 1_u128 << caps_lock;
        let keys = caps | (1_u128 << i);
        let resolve = |layer, raw| caps_layer_action(layer, raw, caps_lock);
        let mut engine = ReportEngine::default();

        for start in [10_000, 20_000] {
            // Uptime and other keys must not turn a short Caps Lock press into a hold.
            let effects = engine.apply_snapshot_with_at(keys, start, resolve);
            assert!(key_is_set(&effects.keyboard, 0x0c));
            assert_eq!(effects.pointer, PointerReport::default());
            engine.apply_snapshot_with_at(caps, start + 1, resolve);
            let effects = engine.apply_snapshot_with_at(keys, start + 999, resolve);
            assert!(key_is_set(&effects.keyboard, 0x0c));
            assert_eq!(effects.pointer, PointerReport::default());
            assert_eq!(
                engine
                    .apply_snapshot_with_at(0, start + 999, resolve)
                    .commands(),
                &[Command::KeyTap(0x39)]
            );
        }

        engine.apply_snapshot_with_at(caps, 30_000, resolve);
        let effects = engine.apply_snapshot_with_at(keys, 31_000, resolve);
        assert_eq!(effects.pointer.y, -8);
        assert!(!key_is_set(&effects.keyboard, 0x0c));
        assert!(
            engine
                .apply_snapshot_with_at(0, 31_001, resolve)
                .commands()
                .is_empty()
        );
        let effects = engine.apply_snapshot_with_at(1_u128 << i, 31_002, resolve);
        assert!(key_is_set(&effects.keyboard, 0x0c));
        assert_eq!(effects.pointer, PointerReport::default());
    }

    #[test]
    fn caps_hold_layer2_release_after_one_second_does_not_tap_without_a_tick() {
        let caps_lock = raw_with_base(Action::Key(0x39));
        for elapsed in [1_000, 1_500] {
            let mut engine = ReportEngine::default();
            let resolve = |layer, raw| caps_layer_action(layer, raw, caps_lock);
            engine.apply_snapshot_with_at(1_u128 << caps_lock, 10_000, resolve);
            assert!(
                engine
                    .apply_snapshot_with_at(0, 10_000 + elapsed, resolve)
                    .commands()
                    .is_empty()
            );
        }
    }

    #[test]
    fn caps_hold_layer2_maps_browser_navigation() {
        let caps_lock = raw_with_base(Action::Key(0x39));
        let q = raw_with_base(Action::Key(0x14));
        let z = raw_with_base(Action::Key(0x1d));
        let mut engine = ReportEngine::default();
        engine.apply_snapshot_with_at(1_u128 << caps_lock, 0, |layer, raw| {
            caps_layer_action(layer, raw, caps_lock)
        });
        let effects = engine.apply_snapshot_with_at(
            (1_u128 << caps_lock) | (1_u128 << q),
            CAPS_TAPPING_TERM_MS,
            |layer, raw| caps_layer_action(layer, raw, caps_lock),
        );
        assert_eq!(effects.consumer, 0x0224);

        let mut engine = ReportEngine::default();
        engine.apply_snapshot_with_at(1_u128 << caps_lock, 0, |layer, raw| {
            caps_layer_action(layer, raw, caps_lock)
        });
        let effects = engine.apply_snapshot_with_at(
            (1_u128 << caps_lock) | (1_u128 << z),
            CAPS_TAPPING_TERM_MS,
            |layer, raw| caps_layer_action(layer, raw, caps_lock),
        );
        assert!(key_is_set(&effects.keyboard, 0x4b));
    }

    #[test]
    fn caps_hold_layer2_moves_scrolls_and_clicks() {
        let caps_lock = raw_with_base(Action::Key(0x39));
        let i = raw_with_base(Action::Key(0x0c));
        let j = raw_with_base(Action::Key(0x0d));
        let u = raw_with_base(Action::Key(0x18));
        let m = raw_with_base(Action::Key(0x10));
        let c = raw_with_base(Action::Key(0x06));
        let v = raw_with_base(Action::Key(0x19));
        let b = raw_with_base(Action::Key(0x05));
        let mut engine = ReportEngine::default();
        engine.apply_snapshot_with_at(1_u128 << caps_lock, 0, |layer, raw| {
            caps_layer_action(layer, raw, caps_lock)
        });
        let effects = engine.apply_snapshot_with_at(
            (1_u128 << caps_lock) | (1_u128 << i),
            CAPS_TAPPING_TERM_MS,
            |layer, raw| caps_layer_action(layer, raw, caps_lock),
        );
        assert_eq!(
            effects.pointer,
            PointerReport {
                buttons: 0,
                x: 0,
                y: -8,
                wheel: 0
            }
        );
        assert!(effects.pointer_changed);
        assert!(
            engine
                .apply_snapshot_with_at(
                    (1_u128 << caps_lock) | (1_u128 << i),
                    CAPS_TAPPING_TERM_MS + 20,
                    |layer, raw| { caps_layer_action(layer, raw, caps_lock) }
                )
                .pointer_changed
        );

        let mut engine = ReportEngine::default();
        engine.apply_snapshot_with_at(1_u128 << caps_lock, 0, |layer, raw| {
            caps_layer_action(layer, raw, caps_lock)
        });
        let effects = engine.apply_snapshot_with_at(
            (1_u128 << caps_lock) | (1_u128 << j) | (1_u128 << c),
            CAPS_TAPPING_TERM_MS,
            |layer, raw| caps_layer_action(layer, raw, caps_lock),
        );
        assert_eq!(
            effects.pointer,
            PointerReport {
                buttons: 1,
                x: -8,
                y: 0,
                wheel: 0
            }
        );
        for (raw, expected) in [(u, 1), (m, -1)] {
            let mut engine = ReportEngine::default();
            engine.apply_snapshot_with_at(1_u128 << caps_lock, 0, |layer, raw| {
                caps_layer_action(layer, raw, caps_lock)
            });
            let effects = engine.apply_snapshot_with_at(
                (1_u128 << caps_lock) | (1_u128 << raw),
                CAPS_TAPPING_TERM_MS,
                |layer, raw| caps_layer_action(layer, raw, caps_lock),
            );
            assert_eq!(effects.pointer.wheel, expected);
        }
        for (raw, expected) in [(c, 1), (v, 2), (b, 4)] {
            let mut engine = ReportEngine::default();
            engine.apply_snapshot_with_at(1_u128 << caps_lock, 0, |layer, raw| {
                caps_layer_action(layer, raw, caps_lock)
            });
            let effects = engine.apply_snapshot_with_at(
                (1_u128 << caps_lock) | (1_u128 << raw),
                CAPS_TAPPING_TERM_MS,
                |layer, raw| caps_layer_action(layer, raw, caps_lock),
            );
            assert_eq!(effects.pointer.buttons, expected);
        }
    }

    #[test]
    fn transparent_function_keys_keep_their_base_action() {
        let mut engine = ReportEngine::default();
        let q = raw_with_base(Action::Key(0x14));
        let effects = engine.apply_snapshot((1_u128 << LEFT_FN_RAW) | (1_u128 << q));
        assert!(key_is_set(&effects.keyboard, 0x14));
    }

    #[test]
    fn action_selected_on_press_survives_fn_release() {
        let mut engine = ReportEngine::default();
        let mute = raw_with_function(Action::Consumer(0x00e2));
        engine.apply_snapshot((1_u128 << LEFT_FN_RAW) | (1_u128 << mute));
        let effects = engine.apply_snapshot(1_u128 << mute);
        assert_eq!(effects.consumer, 0x00e2);
        assert!(!effects.consumer_changed);
        assert_eq!(engine.apply_snapshot(0).consumer, 0);
    }

    #[test]
    fn modifiers_are_encoded_separately() {
        let mut engine = ReportEngine::default();
        let left_control = raw_with_base(Action::Key(0xe0));
        let right_alt = raw_with_base(Action::Key(0xe6));
        let effects = engine.apply_snapshot((1_u128 << left_control) | (1_u128 << right_alt));
        assert_eq!(effects.keyboard.modifiers, (1 << 0) | (1 << 6));
    }

    #[test]
    fn keyboard_report_has_no_padding() {
        assert_eq!(
            core::mem::size_of::<KeyboardReport>(),
            KEYBOARD_REPORT_BYTES
        );
        assert_eq!(
            KeyboardReport::default().as_bytes().len(),
            KEYBOARD_REPORT_BYTES
        );
        assert!(
            KeyboardReport::default()
                .as_bytes()
                .iter()
                .all(|byte| *byte == 0)
        );
    }

    #[cfg(feature = "layout-jis")]
    #[test]
    fn jis_extended_usages_reach_the_keyboard_report() {
        assert_eq!(
            (LAST_BITMAP_USAGE, KEY_BITMAP_BITS, KEYBOARD_REPORT_BYTES),
            (0x8a, 135, 19)
        );
        for usage in [0x87, 0x89, 0x8a] {
            let mut engine = ReportEngine::default();
            let raw = raw_with_base(Action::Key(usage));
            let report = engine.apply_snapshot(1_u128 << raw).keyboard;
            assert!(
                key_is_set(&report, usage),
                "JIS usage {usage:#04x} was dropped"
            );
        }
    }

    #[cfg(not(feature = "layout-jis"))]
    #[test]
    fn standard_layouts_keep_the_existing_report_shape() {
        assert_eq!(
            (LAST_BITMAP_USAGE, KEY_BITMAP_BITS, KEYBOARD_REPORT_BYTES),
            (0x73, 112, 16)
        );
    }

    #[test]
    fn configurable_layers_and_chords_apply_to_reports() {
        let mut engine = ReportEngine::default();
        let effects = engine.apply_snapshot_with((1_u128 << 32) | (1_u128 << 37), |layer, raw| {
            match (layer, raw) {
                (0, 32) => Action::LayerMomentary(1),
                (1, 37) => Action::Chord {
                    modifiers: 1 << 3,
                    key: 0x07,
                },
                _ => Action::Transparent,
            }
        });
        assert_eq!(effects.keyboard.modifiers, 1 << 3);
        assert!(key_is_set(&effects.keyboard, 0x07));
    }
}

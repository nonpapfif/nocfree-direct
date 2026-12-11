#[cfg(any(
    all(feature = "layout-ansi", feature = "layout-iso"),
    all(feature = "layout-ansi", feature = "layout-jis"),
    all(feature = "layout-ansi", feature = "layout-kr"),
    all(feature = "layout-iso", feature = "layout-jis"),
    all(feature = "layout-iso", feature = "layout-kr"),
    all(feature = "layout-jis", feature = "layout-kr"),
))]
compile_error!("select exactly one of layout-ansi, layout-iso, layout-jis, or layout-kr");

#[cfg(not(any(
    feature = "layout-ansi",
    feature = "layout-iso",
    feature = "layout-jis",
    feature = "layout-kr"
)))]
compile_error!("select one of layout-ansi, layout-iso, layout-jis, or layout-kr");

#[cfg_attr(not(feature = "layout-ansi"), allow(dead_code))]
mod ansi;
#[cfg(feature = "layout-iso")]
mod iso;
#[cfg(feature = "layout-jis")]
mod jis;
#[cfg(feature = "layout-kr")]
mod kr;

#[cfg(feature = "layout-ansi")]
use ansi as selected;
#[cfg(feature = "layout-iso")]
use iso as selected;
#[cfg(feature = "layout-jis")]
use jis as selected;
#[cfg(feature = "layout-kr")]
use kr as selected;

pub use selected::{
    EXPANDER_ADDRESSES, EXTRA_LEFT_KEYS, EXTRA_RIGHT_KEYS, KEY_COUNT, LAYOUT_ID, LAYOUT_NAME,
    LEFT_FN_RAW, LEFT_KEY_COUNT, LEFT_ROW_COUNTS, PRODUCT_NAME, RIGHT_FN_RAW, RIGHT_KEY_COUNT,
    RIGHT_ROW_COUNTS, ROW_KEY_COUNTS, VISUAL_TO_RAW,
};

pub const EXPANDER_COUNT: usize = EXPANDER_ADDRESSES.len();
pub const MATRIX_ROWS: usize = ROW_KEY_COUNTS.len();
pub const MATRIX_COLS: usize = 21;
pub const MAX_HALF_KEY_COUNT: usize = if LEFT_KEY_COUNT > RIGHT_KEY_COUNT {
    LEFT_KEY_COUNT
} else {
    RIGHT_KEY_COUNT
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Action {
    #[default]
    Transparent,
    NoAction,
    Fn,
    Key(u8),
    Chord {
        modifiers: u8,
        key: u8,
    },
    Consumer(u16),
    LayerMomentary(u8),
    LayerToggle(u8),
    PointerMove {
        x: i8,
        y: i8,
    },
    PointerWheel(i8),
    PointerButton(u8),
    Reset,
    Boot,
    PairKey(u8),
}

pub const fn base_action(raw: usize) -> Action {
    selected::base_action(raw)
}

pub const fn function_action(raw: usize) -> Action {
    function_action_for(base_action(raw))
}

pub const fn raw_to_visual(raw: usize) -> usize {
    let mut visual = 0;
    while visual < KEY_COUNT {
        if VISUAL_TO_RAW[visual] == raw {
            return visual;
        }
        visual += 1;
    }
    panic!("raw key index outside the selected layout")
}

pub const fn raw_from_matrix(row: usize, col: usize) -> Option<usize> {
    if row >= MATRIX_ROWS || col >= ROW_KEY_COUNTS[row] {
        return None;
    }
    let mut visual = col;
    let mut preceding = 0;
    while preceding < row {
        visual += ROW_KEY_COUNTS[preceding];
        preceding += 1;
    }
    Some(VISUAL_TO_RAW[visual])
}

pub const fn matrix_from_raw(raw: usize) -> Option<(usize, usize)> {
    if raw >= KEY_COUNT {
        return None;
    }
    let visual = raw_to_visual(raw);
    let mut row = 0;
    let mut start = 0;
    while row < MATRIX_ROWS {
        let end = start + ROW_KEY_COUNTS[row];
        if visual < end {
            return Some((row, visual - start));
        }
        start = end;
        row += 1;
    }
    None
}

const fn function_action_for(base: Action) -> Action {
    match base {
        Action::Key(0x29) => Action::Reset,
        Action::Key(0x3a) => Action::Consumer(0x006f),
        Action::Key(0x3b) => Action::Consumer(0x0070),
        Action::Key(0x3c) => Action::Consumer(0x029f),
        Action::Key(0x3d) => Action::Chord {
            modifiers: 1 << 3,
            key: 0x2c,
        },
        Action::Key(0x40) => Action::Consumer(0x00b6),
        Action::Key(0x41) => Action::Consumer(0x00cd),
        Action::Key(0x42) => Action::Consumer(0x00b5),
        Action::Key(0x43) => Action::Consumer(0x00e2),
        Action::Key(0x44) => Action::Consumer(0x00ea),
        Action::Key(0x45) => Action::Consumer(0x00e9),
        Action::Key(0x22) | Action::Key(0x27) | Action::Key(0x4c) => Action::Boot,
        Action::Key(0x2b) => Action::PairKey(0x2b),
        Action::Key(0x2a) => Action::PairKey(0x2a),
        _ => Action::Transparent,
    }
}

pub const fn layered_action(layer: u8, raw: usize) -> Action {
    match layer {
        0 => base_action(raw),
        1 => function_action(raw),
        _ => Action::Transparent,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selected_transform_is_a_permutation() {
        let mut seen = [false; KEY_COUNT];
        for raw in 0..KEY_COUNT {
            let visual = raw_to_visual(raw);
            assert!(!seen[visual], "duplicate visual index {visual}");
            seen[visual] = true;
            assert_eq!(
                raw_from_matrix(
                    matrix_from_raw(raw).unwrap().0,
                    matrix_from_raw(raw).unwrap().1
                ),
                Some(raw)
            );
        }
        assert!(seen.into_iter().all(|value| value));
        assert_eq!(ROW_KEY_COUNTS.iter().sum::<usize>(), KEY_COUNT);
    }

    #[test]
    fn halves_and_function_keys_are_not_swapped() {
        assert!(LEFT_FN_RAW < LEFT_KEY_COUNT);
        assert!(RIGHT_FN_RAW >= LEFT_KEY_COUNT);
        assert_eq!(base_action(LEFT_FN_RAW), Action::Fn);
        assert_eq!(base_action(RIGHT_FN_RAW), Action::Fn);
        assert_eq!(function_action(0), Action::Reset);
    }

    #[test]
    fn function_layer_matches_nocfree_shortcuts_by_key_identity() {
        for raw in 0..KEY_COUNT {
            match base_action(raw) {
                Action::Key(0x22) | Action::Key(0x27) | Action::Key(0x4c) => {
                    assert_eq!(function_action(raw), Action::Boot)
                }
                Action::Key(0x2b) => assert_eq!(function_action(raw), Action::PairKey(0x2b)),
                Action::Key(0x2a) => assert_eq!(function_action(raw), Action::PairKey(0x2a)),
                Action::Key(0x1e..=0x20) | Action::Key(0x0c) | Action::Key(0x10 | 0x11) => {
                    assert_eq!(function_action(raw), Action::Transparent)
                }
                _ => {}
            }
        }
        assert_eq!(function_action_for(Action::Key(0x3e)), Action::Transparent);
        assert_eq!(function_action_for(Action::Key(0x3f)), Action::Transparent);
    }

    #[test]
    fn pairing_keys_live_on_their_own_half() {
        let raw_of = |action| {
            (0..KEY_COUNT)
                .find(|raw| base_action(*raw) == action)
                .unwrap()
        };
        assert!(raw_of(Action::Key(0x2b)) < LEFT_KEY_COUNT);
        assert!(raw_of(Action::Key(0x2a)) >= LEFT_KEY_COUNT);
    }

    #[test]
    fn layered_actions_resolve_fn_and_leave_caps_lock_plain() {
        let caps = (0..KEY_COUNT)
            .find(|raw| base_action(*raw) == Action::Key(0x39))
            .expect("every supported layout must contain a Caps Lock key");
        assert_eq!(layered_action(0, caps), Action::Key(0x39));
        assert_eq!(layered_action(1, 0), Action::Reset);
        assert_eq!(layered_action(0, 0), Action::Key(0x29));
        assert_eq!(layered_action(2, caps), Action::Transparent);
        assert_eq!(layered_action(3, 0), Action::Transparent);
    }

    #[cfg(feature = "layout-ansi")]
    #[test]
    fn ansi_constants_and_known_raw_positions_are_unchanged() {
        assert_eq!((LAYOUT_ID, LAYOUT_NAME), (1, "ANSI"));
        assert_eq!((LEFT_KEY_COUNT, RIGHT_KEY_COUNT, KEY_COUNT), (37, 47, 84));
        assert_eq!(raw_to_visual(0), 0);
        assert_eq!(raw_to_visual(37), 7);
        assert_eq!(function_action(68), Action::Boot);
        assert_eq!(function_action(51), Action::PairKey(0x2a));
        assert_eq!(function_action(12), Action::Boot);
        assert_eq!(function_action(48), Action::Boot);
        assert_eq!(function_action(14), Action::PairKey(0x2b));
        assert_eq!(function_action(8), Action::Transparent);
        assert_eq!(function_action(55), Action::Transparent);
    }

    #[cfg(feature = "layout-iso")]
    #[test]
    fn iso_matches_the_official_extra_left_key_and_non_us_usages() {
        assert_eq!((LAYOUT_ID, LAYOUT_NAME), (2, "ISO"));
        assert_eq!((LEFT_KEY_COUNT, RIGHT_KEY_COUNT, KEY_COUNT), (38, 47, 85));
        assert_eq!(LEFT_ROW_COUNTS, [7, 7, 6, 6, 7, 5]);
        assert!(
            (0..LEFT_KEY_COUNT).any(|raw| base_action(raw) == Action::Key(0x64)),
            "ISO must expose Keyboard Non-US Backslash"
        );
        assert!(
            (LEFT_KEY_COUNT..KEY_COUNT).any(|raw| base_action(raw) == Action::Key(0x32)),
            "ISO must expose Keyboard Non-US Hash"
        );
    }

    #[cfg(feature = "layout-jis")]
    #[test]
    fn jis_matches_the_hardware_tested_custom_zmk_mapping() {
        assert_eq!((LAYOUT_ID, LAYOUT_NAME), (4, "JIS"));
        assert_eq!((LEFT_KEY_COUNT, RIGHT_KEY_COUNT, KEY_COUNT), (37, 48, 85));
        assert_eq!(RIGHT_ROW_COUNTS, [8, 8, 8, 8, 8, 8]);
        for usage in [0x87, 0x89, 0x8a] {
            let raw = (0..KEY_COUNT).find(|raw| base_action(*raw) == Action::Key(usage));
            assert!(raw.is_some(), "JIS usage {usage:#04x} must be present");
            assert_eq!(layered_action(2, raw.unwrap()), Action::Transparent);
        }
    }

    #[cfg(feature = "layout-kr")]
    #[test]
    fn kr_duplicates_the_verified_boundary_keys() {
        assert_eq!((LAYOUT_ID, LAYOUT_NAME), (3, "KR"));
        assert_eq!((LEFT_KEY_COUNT, RIGHT_KEY_COUNT, KEY_COUNT), (39, 50, 89));
        assert_eq!((EXTRA_LEFT_KEYS, EXTRA_RIGHT_KEYS), (0, 4));
        for usage in [0x3f, 0x23, 0x1c, 0x0b, 0x05] {
            assert_eq!(
                (0..KEY_COUNT)
                    .filter(|raw| base_action(*raw) == Action::Key(usage))
                    .count(),
                2,
                "KR boundary usage {usage:#04x} must appear on both halves"
            );
        }
    }

    #[cfg(feature = "layout-kr")]
    #[test]
    fn kr_right_uses_the_verified_physical_row_order() {
        let right_rows: [&[usize]; 6] = [
            &VISUAL_TO_RAW[7..17],
            &VISUAL_TO_RAW[24..33],
            &VISUAL_TO_RAW[40..49],
            &VISUAL_TO_RAW[56..63],
            &VISUAL_TO_RAW[69..77],
            &VISUAL_TO_RAW[82..89],
        ];
        assert_eq!(RIGHT_ROW_COUNTS, [8, 8, 8, 7, 8, 7]);
        assert_eq!(RIGHT_FN_RAW, 80);
        assert_eq!(right_rows[0], [39, 40, 41, 42, 43, 44, 45, 46, 85, 86]);
        assert_eq!(right_rows[1], [47, 48, 49, 50, 51, 52, 53, 54, 87]);
        assert_eq!(right_rows[2], [55, 56, 57, 58, 59, 60, 61, 62, 88]);
        assert_eq!(right_rows[3], [63, 64, 65, 66, 67, 68, 69]);
        assert_eq!(right_rows[4], [70, 71, 72, 73, 74, 75, 76, 77]);
        assert_eq!(right_rows[5], [78, 79, 80, 81, 82, 83, 84]);
        assert_eq!(base_action(39), Action::Key(0x3f));
        assert_eq!(base_action(47), Action::Key(0x23));
        assert_eq!(base_action(70), Action::Key(0x05));
        assert_eq!(base_action(80), Action::Fn);
    }

    #[cfg(feature = "layout-kr")]
    #[test]
    fn kr_left_uses_the_verified_six_port_mapping() {
        assert_eq!((LAYOUT_ID, LAYOUT_NAME), (3, "KR"));
        assert_eq!(LEFT_ROW_COUNTS, [7, 7, 7, 7, 6, 5]);
        assert_eq!(EXTRA_LEFT_KEYS, 0);
        assert_eq!(LEFT_FN_RAW, 34);
        assert_eq!(base_action(20), Action::Key(0x1c));
        assert_eq!(base_action(27), Action::Key(0x0b));
    }
}

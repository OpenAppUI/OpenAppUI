//! plat-12: the UTF-8 contract at the public raw-winit replay boundary.
//!
//! Synthetic protocol evidence only. These inputs already contain winit byte
//! offsets; they cannot prove its Win32 UTF-16 conversion or live CJK acceptance.
//! In particular a valid byte8 must remain8, even when an upstream fallback
//! mistakenly meant byte4. R11 is not repaired by a downstream clamp.

#![forbid(unsafe_code)]

use openapp_platform::ime_trace::{to_ui_events, ImeTraceEvent};
use openapp_platform::UiEvent;

// SEAM-TEST-TAXONOMY: cell=plat-12 × UTF8-boundary; kind=mechanism-witness; mechanism=raw two-emoji preedit through the public production replay boundary preserves exact valid byte tuples and snaps malformed tuples
#[test]
fn two_emoji_preedit_preserves_utf8_tuples_and_snaps_malformed_ranges() {
    let cases = [
        ((0, 0), (0, 0)),
        ((4, 4), (4, 4)), // after the first four-byte emoji
        ((8, 8), (8, 8)), // after the second; no guessed upstream repair
        ((4, 8), (4, 8)), // selected second emoji
        ((99, 99), (8, 8)),
        ((usize::MAX, usize::MAX), (8, 8)),
        ((1, 3), (0, 0)), // within the first emoji
        ((5, 7), (4, 4)), // within the second emoji
        ((7, 5), (4, 4)), // reversed and misaligned
        ((8, 4), (4, 4)), // reversed but both endpoints aligned
    ];
    for (raw, expected) in cases {
        let events = to_ui_events(&ImeTraceEvent::Preedit {
            text: "😀😀".into(),
            cursor: Some(raw),
        });
        match events.as_slice() {
            [UiEvent::ImeComposition { preedit, cursor }] => {
                assert_eq!(preedit, "😀😀", "preedit bytes remain unchanged");
                assert_eq!(*cursor, Some(expected), "raw tuple {raw:?}");
            }
            other => panic!("expected one composition, got {other:?}"),
        }
    }
}

#[test]
fn mixed_ascii_emoji_offsets_are_bytes_and_absent_cursor_stays_absent() {
    for raw in [(1, 1), (5, 5), (6, 6), (1, 5)] {
        let events = to_ui_events(&ImeTraceEvent::Preedit {
            text: "a😀b".into(),
            cursor: Some(raw),
        });
        match events.as_slice() {
            [UiEvent::ImeComposition { preedit, cursor }] => {
                assert_eq!(preedit, "a😀b");
                assert_eq!(*cursor, Some(raw), "valid byte tuple {raw:?}");
            }
            other => panic!("expected one composition, got {other:?}"),
        }
    }
    let events = to_ui_events(&ImeTraceEvent::Preedit {
        text: "😀😀".into(),
        cursor: None,
    });
    assert!(matches!(
        events.as_slice(),
        [UiEvent::ImeComposition { cursor: None, .. }]
    ));
}
